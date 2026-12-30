#![allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]

mod adaptive;
mod air;
pub mod atc;
pub mod audit;
mod ball_cam;
pub mod cad;
mod contact;
mod feed;
mod guide;
mod lateral;
mod links;
mod material;
mod metrology;
mod motion;
pub mod program;
mod rest;
mod routing;
mod sampling;
pub mod sim;
mod solid;
pub mod stock;
pub mod sweep;
mod workpieces;

mod cabinet;
mod conveyor;
mod coolant;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod gpu_present;
pub mod machine;
mod magazine;
mod mesh;
mod pendant;
mod turnover;
use base64::{engine::general_purpose::STANDARD, Engine};
use glam::{vec3, Mat4, Vec3};
pub use mesh::export_stl;
use mesh::*;
use rayon::prelude::*;
use serde_json::{json, Value};
use sim::Simulation;

use std::panic::{catch_unwind, AssertUnwindSafe};
use wgpu::{self as gpu, util::DeviceExt};

const SHADOW_SIZE: u32 = 2048;
const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8Unorm;
const DEPTH: gpu::TextureFormat = gpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const DETAIL: u32 = 216;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Scene {
    lens: [f32; 4],
    view: [f32; 16],
    sun: [f32; 16],
    eye: [f32; 4],
    tip: [f32; 4],
    params: [f32; 4],
    axes: [f32; 4],
    status: [f32; 4],
    models: [[f32; 16]; machine::COUNT],
    stock_finish: [f32; 4],
}

/// Fixed engraving atlas. Generate filtered levels once at startup so the
/// typesetting on the console and fascia doesn't sparkle under camera motion.
fn lettering(device: &gpu::Device, queue: &gpu::Queue) -> (gpu::TextureView, gpu::Sampler) {
    let texture = device.create_texture(&gpu::TextureDescriptor {
        label: Some("Cabinet printed legends"),
        size: gpu::Extent3d {
            width: 2048,
            height: 1024,
            depth_or_array_layers: 1,
        },
        mip_level_count: 9,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: gpu::TextureFormat::R8Unorm,
        usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut pixels = Vec::with_capacity(2048 * 1024);
    for run in include_bytes!("lettering.rle").chunks_exact(2) {
        pixels.resize(pixels.len() + usize::from(run[0]) + 1, run[1]);
    }
    assert_eq!(pixels.len(), 2048 * 1024);
    for level in 0..9 {
        let w = 2048u32 >> level;
        let h = 1024u32 >> level;
        queue.write_texture(
            gpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level,
                origin: gpu::Origin3d::ZERO,
                aspect: gpu::TextureAspect::All,
            },
            &pixels,
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w),
                rows_per_image: None,
            },
            gpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let stride = w as usize;
        for i in 0..pixels.len() / 4 {
            let k = 2 * i + i / (stride / 2) * stride;
            let sum = u16::from(pixels[k])
                + u16::from(pixels[k + 1])
                + u16::from(pixels[k + stride])
                + u16::from(pixels[k + stride + 1]);
            pixels[i] = ((sum + 2) / 4) as u8;
        }
        pixels.truncate(pixels.len() / 4);
    }
    (
        texture.create_view(&Default::default()),
        device.create_sampler(&gpu::SamplerDescriptor {
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            mipmap_filter: gpu::FilterMode::Linear,
            ..Default::default()
        }),
    )
}

struct Geometry {
    vertices: gpu::Buffer,
    indices: gpu::Buffer,
    count: u32,
}
impl Geometry {
    fn update(&mut self, device: &gpu::Device, queue: &gpu::Queue, mesh: Mesh) {
        if mesh.indices.is_empty() {
            self.count = 0;
            return;
        }
        let vertices = bytemuck::cast_slice(&mesh.vertices);
        let indices = bytemuck::cast_slice(&mesh.indices);
        if self.vertices.size() < vertices.len() as u64
            || self.indices.size() < indices.len() as u64
        {
            *self = Self::new(device, mesh);
        } else {
            queue.write_buffer(&self.vertices, 0, vertices);
            queue.write_buffer(&self.indices, 0, indices);
            self.count = mesh.indices.len() as u32;
        }
    }
    fn new(device: &gpu::Device, mesh: Mesh) -> Self {
        let buffer = |contents: &[u8], usage| {
            device.create_buffer_init(&gpu::util::BufferInitDescriptor {
                label: None,
                contents,
                usage: usage | gpu::BufferUsages::COPY_DST,
            })
        };
        Self {
            vertices: buffer(
                bytemuck::cast_slice(&mesh.vertices),
                gpu::BufferUsages::VERTEX,
            ),
            indices: buffer(
                bytemuck::cast_slice(&mesh.indices),
                gpu::BufferUsages::INDEX,
            ),
            count: mesh.indices.len() as u32,
        }
    }
}
fn texture(
    device: &gpu::Device,
    w: u32,
    h: u32,
    samples: u32,
    format: gpu::TextureFormat,
    usage: gpu::TextureUsages,
) -> gpu::Texture {
    device.create_texture(&gpu::TextureDescriptor {
        label: None,
        size: gpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: gpu::TextureDimension::D2,
        format,
        usage: usage | gpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}
struct Targets {
    width: u32,
    height: u32,
    color: gpu::Texture,
    output: gpu::TextureView,
    msaa: gpu::TextureView,
    depth: gpu::TextureView,
    visibility: gpu::TextureView,
    contact_binding: gpu::BindGroup,
    post_output: gpu::TextureView,
    post_binding: gpu::BindGroup,
    read: gpu::Buffer,
}
impl Targets {
    fn new(
        d: &gpu::Device,
        w: u32,
        h: u32,
        contact: &gpu::RenderPipeline,
        post: &gpu::RenderPipeline,
        camera: &gpu::Buffer,
    ) -> Self {
        let hh = h + DETAIL;
        let color = texture(
            d,
            w,
            hh,
            1,
            FORMAT,
            gpu::TextureUsages::COPY_SRC | gpu::TextureUsages::TEXTURE_BINDING,
        );
        let post_output = color.create_view(&Default::default());
        let output = texture(d, w, hh, 1, FORMAT, gpu::TextureUsages::TEXTURE_BINDING)
            .create_view(&Default::default());
        let msaa = texture(d, w, hh, SAMPLES, FORMAT, gpu::TextureUsages::empty())
            .create_view(&Default::default());
        let depth = texture(
            d,
            w,
            hh,
            SAMPLES,
            DEPTH,
            gpu::TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default());
        let visibility = texture(
            d,
            w,
            hh,
            1,
            gpu::TextureFormat::R8Unorm,
            gpu::TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default());
        let contact_binding = d.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Contact depth"),
            layout: &contact.get_bind_group_layout(0),
            entries: &[
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::TextureView(&depth),
                },
                gpu::BindGroupEntry {
                    binding: 2,
                    resource: camera.as_entire_binding(),
                },
            ],
        });
        let post_binding = d.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Contact shadow inputs"),
            layout: &post.get_bind_group_layout(0),
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(&output),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::TextureView(&depth),
                },
                gpu::BindGroupEntry {
                    binding: 2,
                    resource: camera.as_entire_binding(),
                },
                gpu::BindGroupEntry {
                    binding: 3,
                    resource: gpu::BindingResource::TextureView(&visibility),
                },
            ],
        });
        let read = d.create_buffer(&gpu::BufferDescriptor {
            label: None,
            size: (w * hh * 4) as u64,
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            width: w,
            height: h,
            color,
            output,
            msaa,
            depth,
            visibility,
            contact_binding,
            post_binding,
            post_output,
            read,
        }
    }
}

pub struct Renderer {
    device: gpu::Device,
    queue: gpu::Queue,
    targets: Targets,
    main: gpu::RenderPipeline,
    contact: gpu::RenderPipeline,
    post: gpu::RenderPipeline,
    depth: gpu::RenderPipeline,
    shadow: gpu::TextureView,
    uniforms: [gpu::Buffer; 2],
    bindings: [gpu::BindGroup; 3],
    meshes: Vec<Geometry>,
    turnover: Option<(Geometry, f32)>,
    pixels: Vec<u8>,
    samples: Option<sampling::Stack>,
    reduced: Vec<u8>,
    last_view: Option<sampling::View>,
    pub data: [f64; 58],
    pub sim: Simulation,
    source: String,
    original: Option<Vec<u8>>,
    design: Option<Geometry>,
    clip_inverse: Mat4,
    target: Option<cam::Target>,
    deviation_limit: f32,
    previous: Option<stock::Stock>,
    show_columns: bool,
    contours: Option<contour::Index>,
    contact_cursor: Option<contour::Cursor>,
    seat_time: Option<f64>,
    tiles: Vec<Geometry>,
    path_index: usize,
    shadow_key: Option<(u64, u32, [u32; 3], u8)>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    presenter: Option<gpu_present::GpuPresenter>,
    #[cfg(target_os = "windows")]
    is_software_gpu: bool,
    reply: Vec<u8>,
}
impl Renderer {
    pub fn new() -> Option<Self> {
        #[cfg(target_os = "windows")]
        let adapter = {
            let dx12 = gpu::Instance::new(&gpu::InstanceDescriptor {
                backends: gpu::Backends::DX12,
                ..Default::default()
            });
            pollster::block_on(dx12.request_adapter(&gpu::RequestAdapterOptions {
                power_preference: gpu::PowerPreference::HighPerformance,
                ..Default::default()
            }))
            .or_else(|| {
                let any = gpu::Instance::new(&gpu::InstanceDescriptor::default());
                pollster::block_on(any.request_adapter(&gpu::RequestAdapterOptions {
                    power_preference: gpu::PowerPreference::HighPerformance,
                    ..Default::default()
                }))
            })
        }?;
        #[cfg(target_os = "macos")]
        let adapter = {
            let mtl = gpu::Instance::new(&gpu::InstanceDescriptor {
                backends: gpu::Backends::METAL,
                ..Default::default()
            });
            pollster::block_on(mtl.request_adapter(&gpu::RequestAdapterOptions {
                power_preference: gpu::PowerPreference::HighPerformance,
                ..Default::default()
            }))
        }?;
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let adapter = {
            let instance = gpu::Instance::new(&gpu::InstanceDescriptor::default());
            pollster::block_on(instance.request_adapter(&gpu::RequestAdapterOptions {
                power_preference: gpu::PowerPreference::HighPerformance,
                ..Default::default()
            }))
        }?;
        #[cfg(target_os = "windows")]
        let is_software_gpu = adapter.get_info().device_type == gpu::DeviceType::Cpu;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default(), None)).ok()?;
        let shader = device.create_shader_module(gpu::include_wgsl!("metal.wgsl"));
        let formats = [Some(gpu::ColorTargetState {
            format: FORMAT,
            blend: Some(gpu::BlendState::ALPHA_BLENDING),
            write_mask: gpu::ColorWrites::ALL,
        })];
        let attributes = gpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32,3=>Float32];
        let make_pipeline = |is_shadow: bool| {
            device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: gpu::VertexState {
                    module: &shader,
                    entry_point: Some(if is_shadow { "depth_main" } else { "vs" }),
                    compilation_options: Default::default(),
                    buffers: &[gpu::VertexBufferLayout {
                        array_stride: 32,
                        step_mode: gpu::VertexStepMode::Vertex,
                        attributes: &attributes,
                    }],
                },
                primitive: Default::default(),
                fragment: if is_shadow {
                    None
                } else {
                    Some(gpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs"),
                        compilation_options: Default::default(),
                        targets: &formats,
                    })
                },
                depth_stencil: Some(gpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: true,
                    depth_compare: gpu::CompareFunction::Less,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: gpu::MultisampleState {
                    count: if is_shadow { 1 } else { SAMPLES },
                    ..Default::default()
                },
                multiview: None,
                cache: None,
            })
        };
        let main = make_pipeline(false);
        let depth = make_pipeline(true);
        let contact_shader = device.create_shader_module(gpu::include_wgsl!("contact_light.wgsl"));
        let screen_pass = |entry: &str, targets: &[Option<gpu::ColorTargetState>]| {
            device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                label: Some("Contact shadows"),
                layout: None,
                vertex: gpu::VertexState {
                    module: &contact_shader,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(gpu::FragmentState {
                    module: &contact_shader,
                    entry_point: Some(entry),
                    targets,
                    compilation_options: Default::default(),
                }),
                depth_stencil: None,
                primitive: Default::default(),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let contact = screen_pass(
            "contact",
            &[Some(gpu::ColorTargetState {
                format: gpu::TextureFormat::R8Unorm,
                blend: None,
                write_mask: gpu::ColorWrites::RED,
            })],
        );
        let post = screen_pass("fs", &formats);
        let shadow = texture(
            &device,
            SHADOW_SIZE,
            SHADOW_SIZE,
            1,
            DEPTH,
            gpu::TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default());
        let sampler = device.create_sampler(&gpu::SamplerDescriptor {
            compare: Some(gpu::CompareFunction::LessEqual),
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = std::array::from_fn(|_| {
            device.create_buffer(&gpu::BufferDescriptor {
                label: None,
                size: std::mem::size_of::<Scene>() as u64,
                usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let (letter_texture, letter_sampler) = lettering(&device, &queue);
        let bindings = std::array::from_fn(|i| {
            let mut entries = vec![gpu::BindGroupEntry {
                binding: 0,
                resource: uniforms[i % 2].as_entire_binding(),
            }];
            if i < 2 {
                entries.push(gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::TextureView(&shadow),
                });
                entries.push(gpu::BindGroupEntry {
                    binding: 2,
                    resource: gpu::BindingResource::Sampler(&sampler),
                });
                entries.push(gpu::BindGroupEntry {
                    binding: 3,
                    resource: gpu::BindingResource::TextureView(&letter_texture),
                });
                entries.push(gpu::BindGroupEntry {
                    binding: 4,
                    resource: gpu::BindingResource::Sampler(&letter_sampler),
                });
            }
            device.create_bind_group(&gpu::BindGroupDescriptor {
                label: None,
                layout: &if i < 2 {
                    main.get_bind_group_layout(0)
                } else {
                    depth.get_bind_group_layout(0)
                },
                entries: &entries,
            })
        });
        let mut floor = Mesh::default();
        floor.block(
            vec3(0., 0., machine::GROUND - 1.),
            vec3(44000., 44000., 2.),
            FLOOR,
        );
        let (setup, code) = parts::example(0);
        let sim = Simulation::new(setup, &code).ok()?;
        let mut meshes: Vec<_> = [
            floor,
            machine::base(),
            fixture(&sim.setup),
            Mesh::default(),
            machine::head(),
            Mesh::default(),
            Mesh::default(),
            machine::cradle(),
            chips(),
            machine::carriage(),
            machine::saddle(),
            machine::x_cover(),
            machine::x_cover(),
            machine::y_cover(),
            machine::y_cover(),
            machine::z_cover(),
            machine::z_cover(),
            cabinet::wall(-1.),
            cabinet::wall(1.),
            cabinet::exterior(),
            machine::column(),
            Mesh::default(),
            cabinet::door(),
            magazine::bracket(),
            magazine::slide(),
            magazine::rotor(&sim.program, &sim.setup),
        ]
        .into_iter()
        .map(|m| Geometry::new(&device, m))
        .collect();
        for slot in 0..atc::POCKETS {
            let item = sim
                .program
                .magazine
                .get(slot)
                .map_or_else(Mesh::default, |&j| tool(&sim.setup.tools[j]));
            meshes.push(Geometry::new(&device, item));
        }
        let targets = Targets::new(&device, 384, 240, &contact, &post, &uniforms[0]);
        Some(Self {
            device,
            queue,
            main,
            contact,
            post,
            depth,
            shadow,
            bindings,
            uniforms,
            meshes,
            turnover: None,
            targets,
            pixels: vec![],
            samples: None,
            reduced: Vec::new(),
            last_view: None,
            sim,
            source: code,
            original: None,
            design: None,
            clip_inverse: Mat4::IDENTITY,
            target: None,
            deviation_limit: 1.,
            tiles: vec![],
            previous: None,
            show_columns: false,
            contours: None,
            contact_cursor: None,
            seat_time: None,
            path_index: usize::MAX,
            shadow_key: None,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            presenter: None,
            #[cfg(target_os = "windows")]
            is_software_gpu,
            reply: vec![0],
            data: [0.; 58],
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        w: u32,
        h: u32,
        t: f64,
        yaw: f32,
        elevation: f32,
        zoom: f32,
        flags: u32,
    ) -> &[u8] {
        assert!(w.is_multiple_of(64) && (384..=4096).contains(&w) && (128..=4096).contains(&h));
        let stage = (flags & sampling::MASK) >> sampling::SHIFT;
        let view = sampling::View {
            width: w,
            height: h,
            time: t,
            yaw,
            elevation,
            zoom,
            flags: flags & !(sampling::MASK | sampling::LIVE),
        };
        let start = std::time::Instant::now();
        let visual = flags & (8 | (1 << 22)) == 0;
        if (1..=4).contains(&stage) && visual {
            let mut stack = sampling::Stack::begin(self.samples.take(), view, stage);
            // Changing the atlas height shifts screen-space dithering in
            // the tool camera. Reuse its exact pixels for a stationary pose.
            let mut main = view;
            if self.last_view == Some(view) && flags & 16 != 0 {
                stack.keep_inset(&self.pixels);
                main.flags &= !16;
            }
            for shift in stack.shifts() {
                self.render_scene(main, view.scale(), shift);
                stack.add(&self.pixels);
            }
            stack.resolve(&mut self.pixels);
            self.samples = Some(stack);
        } else {
            self.samples = None;
            let scale = if visual && flags & sampling::LIVE != 0 {
                view.scale()
            } else {
                1
            };
            self.render_scene(view, scale, Mat4::IDENTITY);
            if scale == 2 {
                view.downsample(&mut self.pixels, &mut self.reduced);
            }
        }
        self.last_view = Some(view);
        self.data[31] = start.elapsed().as_secs_f64() * 1000.;
        &self.pixels
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    pub fn enable_gpu(&mut self) -> bool {
        if self.presenter.is_some() {
            return true;
        }
        // Windows WARP (Microsoft Basic Render Driver, DeviceType::Cpu) does not
        // reliably support cross-API DX12<->D3D11 shared fences/textures; fall back
        // cleanly to the standard CPU readback path on software-only Windows hosts.
        #[cfg(target_os = "windows")]
        if self.is_software_gpu {
            return false;
        }
        self.presenter = gpu_present::GpuPresenter::new(&self.device);
        self.presenter.is_some()
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[allow(clippy::too_many_arguments)]
    pub fn render_gpu(
        &mut self,
        width: u32,
        height: u32,
        t: f64,
        yaw: f32,
        elevation: f32,
        zoom: f32,
        flags: u32,
    ) -> bool {
        let (width, height) = (width.clamp(64, 3072) & !63, height.clamp(64, 2048));
        if self.presenter.is_none() && !self.enable_gpu() {
            return false;
        }
        {
            let device = &self.device;
            if !self
                .presenter
                .as_mut()
                .unwrap()
                .ensure_main(device, width, height)
            {
                return false;
            }
        }
        let stage = (flags & sampling::MASK) >> sampling::SHIFT;
        let view = sampling::View {
            width,
            height,
            time: t,
            yaw,
            elevation,
            zoom,
            flags: flags & !(sampling::MASK | sampling::LIVE),
        };
        let start = std::time::Instant::now();
        let visual = flags & (8 | (1 << 22)) == 0;
        let want_inset = flags & 16 != 0;
        let ok = if (1..=4).contains(&stage) && visual {
            let (clear_first, pairs) = {
                let device = &self.device;
                self.presenter
                    .as_mut()
                    .unwrap()
                    .begin_accum(device, view, stage)
            };
            let mut main = view;
            let reuse_inset = self.last_view == Some(view) && want_inset;
            if reuse_inset {
                main.flags &= !16;
            }
            let scale = view.scale();
            let shifts = sampling::shifts_for(view, pairs);
            let mut last_sub = None;
            for (si, shift) in shifts.into_iter().enumerate() {
                let mut encoder = self.encode_scene(main, scale, shift);
                {
                    let p = self.presenter.as_ref().unwrap();
                    p.encode_accum_sample(
                        &self.device,
                        &self.queue,
                        &mut encoder,
                        &self.targets.post_output,
                        scale,
                        clear_first && si == 0,
                    );
                }
                if si == 1 {
                    let inset_src = if want_inset && !reuse_inset {
                        Some((&self.targets.post_output, height * scale))
                    } else {
                        None
                    };
                    self.presenter.as_mut().unwrap().encode_resolve_and_inset(
                        &self.device,
                        &self.queue,
                        &mut encoder,
                        inset_src,
                    );
                }
                last_sub = Some(self.queue.submit([encoder.finish()]));
            }
            self.presenter.as_mut().unwrap().publish(
                &self.device,
                last_sub,
                want_inset && !reuse_inset,
            )
        } else {
            self.presenter.as_mut().unwrap().reset_accum();
            let scale = if visual && flags & sampling::LIVE != 0 {
                view.scale()
            } else {
                1
            };
            let mut encoder = self.encode_scene(view, scale, Mat4::IDENTITY);
            let inset_off = want_inset.then_some(height * scale);
            self.presenter.as_ref().unwrap().encode_direct_present(
                &self.device,
                &self.queue,
                &mut encoder,
                &self.targets.post_output,
                scale,
                inset_off,
            );
            let sub = self.queue.submit([encoder.finish()]);
            self.presenter
                .as_mut()
                .unwrap()
                .publish(&self.device, Some(sub), want_inset)
        };
        if ok {
            self.last_view = Some(view);
            self.data[31] = start.elapsed().as_secs_f64() * 1000.;
        }
        ok
    }

    fn render_scene(&mut self, request: sampling::View, scale: u32, shift: Mat4) {
        let mut encoder = self.encode_scene(request, scale, shift);
        let target = &self.targets;
        let w = target.width;
        encoder.copy_texture_to_buffer(
            target.color.as_image_copy(),
            gpu::TexelCopyBufferInfo {
                buffer: &target.read,
                layout: gpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: None,
                },
            },
            target.color.size(),
        );
        self.queue.submit([encoder.finish()]);
        let slice = target.read.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(gpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(gpu::Maintain::Wait);
        rx.recv().unwrap().unwrap();
        self.pixels.clear();
        self.pixels.extend_from_slice(&slice.get_mapped_range());
        target.read.unmap();
    }

    fn encode_scene(
        &mut self,
        request: sampling::View,
        scale: u32,
        shift: Mat4,
    ) -> gpu::CommandEncoder {
        let sampling::View {
            width,
            height,
            time: t,
            yaw,
            elevation,
            zoom,
            flags,
        } = request;
        let (w, h) = (width * scale, height * scale);
        if self.targets.width != w || self.targets.height != h {
            self.targets = Targets::new(
                &self.device,
                w,
                h,
                &self.contact,
                &self.post,
                &self.uniforms[0],
            )
        }
        let target = &self.targets;
        let preview = flags & (1 << 19) != 0 && self.design.is_some();
        let fixture_only = flags & (1 << 20) != 0 && !preview;
        let overlay = fixture_only && flags & (1 << 21) != 0;
        // Design inspection is independent of the live table pose and tool.
        let flags = if preview {
            32
        } else if fixture_only {
            36
        } else {
            flags
        };
        let start = std::time::Instant::now();
        let state = self.sim.seek(t);
        let show_seats = overlay && self.seat_time == Some(state.time);
        let m = state.movement;
        let setup = &self.sim.setup;
        let tool_def = &setup.tools[m.tool];
        let point = state.point;
        let pose = machine::Pose::new(setup, point);
        let table = if preview { Mat4::IDENTITY } else { pose.part };
        let model_height = self.target.as_ref().map_or(setup.height, |s| s.size.z);
        let tip = pose.tip;
        let loaded = state.spindle_tool();
        let gauge = if loaded.is_some() {
            tool_def.length
        } else {
            0.
        };
        let axes = pose.axes(gauge);
        let cycle = self.sim.program.cycle(state.time);
        let changing =
            cycle.is_some() && !preview && !fixture_only && flags & 32 == 0 && flags & 4 != 0;
        let travel_y = pose.carriage.w_axis.y;
        let wide_requested = flags & 128 != 0 && flags & 4 != 0;
        let auto_atc = changing && flags & (1 | 256) != 0 && flags & (1 << 18) == 0;
        let wide = wide_requested && !auto_atc;
        let guided = self.sim.program.flip.is_some() && turnover::enabled(setup);
        let flip_anim = (!preview && !fixture_only)
            .then(|| self.sim.program.flip.map(|i| self.sim.program.moves[i]))
            .flatten()
            .filter(|fm| state.time >= fm.start && state.time < fm.end)
            .map(|fm| {
                let u =
                    ((state.time - fm.start) / (fm.end - fm.start).max(1e-6)).clamp(0., 1.) as f32;
                let (lift, angle, xform) = flip_pose(u, setup.depth, setup.height, guided);
                (u, lift, angle, xform)
            });
        if guided {
            let (u, lift, angle, _) = flip_anim.unwrap_or((0., 0., 0., Mat4::IDENTITY));
            if self.turnover.as_ref().is_none_or(|(_, t)| *t != u) {
                let jaws = turnover::mesh(setup, u, lift, angle);
                if let Some((g, t)) = &mut self.turnover {
                    g.update(&self.device, &self.queue, jaws);
                    *t = u;
                } else {
                    self.turnover = Some((Geometry::new(&self.device, jaws), u));
                }
            }
        }
        // Older manual flips have no programmed parking move.
        let flip_retract = flip_anim.filter(|_| !guided).map_or(0., |(u, _, _, _)| {
            let clear = (setup.depth * 0.55 + setup.height * 0.45).max(48.) + 75.;
            smoothstep(u / 0.14) * (1. - smoothstep((u - 0.88) / 0.12)) * clear
        });
        let tip = tip + Vec3::Z * flip_retract;
        let axes = if flip_retract > 0. {
            machine::Pose {
                tip,
                carriage: pose.carriage,
                cradle: pose.cradle,
                part: pose.part,
            }
            .axes(gauge)
        } else {
            axes
        };
        let manual_door = if wide {
            ((flags >> 10) & 255) as f32 / 255.
        } else {
            0.
        };
        let flip_door = if wide && !guided {
            flip_anim.map_or(0., |(u, _, _, _)| {
                smoothstep(u / 0.14) * (1. - smoothstep((u - 0.88) / 0.12))
            })
        } else {
            0.
        };
        let door = manual_door.max(flip_door);
        let inspecting = wide && (manual_door > 0. || flags & (1 << 18) != 0);
        let coolant = flags & 512 != 0
            && flags & 32 == 0
            && m.coolant
            && state.alarm.is_none()
            && !inspecting;
        let t = state.time as f32;
        let index = self
            .sim
            .program
            .moves
            .partition_point(|s| s.end <= state.time);
        let spin = state.turns.fract() as f32 * std::f32::consts::TAU;
        let spindle = Mat4::from_translation(tip);
        // In part-only mode the display surface follows the stock's underside.
        let floor = if preview {
            Mat4::from_translation(-Vec3::Z * (model_height + machine::GROUND))
        } else if flags & 4 != 0 {
            Mat4::IDENTITY
        } else {
            table
                * Mat4::from_translation(-Vec3::Z * (setup.height + setup.lift() + machine::GROUND))
        };
        let main_models = [
            floor,
            Mat4::IDENTITY,
            if fixture_only {
                Mat4::IDENTITY
            } else {
                table * Mat4::from_translation(-Vec3::Z * (setup.height + setup.lift()))
            },
            if fixture_only {
                Mat4::IDENTITY
            } else if let Some((_, _, _, fx)) = flip_anim {
                table * fx
            } else {
                table
            },
            spindle * Mat4::from_translation(Vec3::Z * gauge),
            spindle * Mat4::from_rotation_z(spin),
            table,
            pose.cradle,
            spindle,
            axes[0],
            axes[1],
            axes[2],
            axes[3],
            axes[4],
            axes[5],
            axes[6],
            axes[7],
            Mat4::IDENTITY,
            Mat4::IDENTITY,
            Mat4::IDENTITY,
            Mat4::IDENTITY,
            spindle,
            Mat4::from_translation(-Vec3::X * cabinet::DOOR_STROKE * door),
        ];
        let atc_models = magazine::transforms(&self.sim.program, setup, m.tool, state.changer);
        let models: [[f32; 16]; machine::COUNT] = std::array::from_fn(|i| {
            if i < magazine::START {
                main_models[i].to_cols_array()
            } else {
                atc_models[i - magazine::START].to_cols_array()
            }
        });
        let cabin = flags & 256 != 0 && !wide && flags & 4 != 0;
        let span = if wide {
            2120.
        } else if cabin {
            528.
        } else {
            215.
        };
        // Widen smoothly during approach/return to keep both the tool and
        // parked magazine in frame before cutting to the normal work view.
        let approach = cycle.map_or(0., |c| {
            let a = ((c.edges[0] - state.time) / (c.edges[0] - c.start).max(1e-6))
                .max((state.time - c.edges[8]) / (c.end - c.edges[8]).max(1e-6))
                .clamp(0., 1.) as f32;
            a * a * (3. - 2. * a)
        });
        let station = vec3(-203., 0., 210.).lerp(
            vec3((tip.x + atc::PARK_X) * 0.5, 0., (tip.z + 220.) * 0.5),
            approach,
        );
        let focus = if auto_atc {
            station
        } else if fixture_only {
            Vec3::ZERO
        } else if preview {
            -Vec3::Z * model_height * 0.5
        } else if wide || cabin {
            Vec3::ZERO
        } else {
            Vec3::Y * travel_y
        };
        let sun = Mat4::orthographic_rh(-span, span, -span, span, 10., 6800.)
            * Mat4::look_at_rh(focus + vec3(-680., -1050., 1180.) * 2., focus, Vec3::Z);
        let orbit = flags & 1 != 0;
        let progress = (state.time / self.sim.program.total) as f32;
        let yaw = if auto_atc && orbit {
            0.43
        } else if orbit && wide {
            -0.238 + 0.062 * (progress * 6.).sin()
        } else if orbit && cabin {
            0.315 + 0.22 * (progress * 7.5).sin()
        } else if orbit {
            0.55 + 0.46 * (progress * 8.).sin()
        } else {
            yaw
        };
        let el = if auto_atc && orbit {
            0.32
        } else if orbit && wide {
            0.129 + 0.023 * (progress * 6.).cos()
        } else if orbit && cabin {
            0.37 + 0.05 * (progress * 6.).cos()
        } else if orbit {
            0.73 + 0.13 * (progress * 11.).sin()
        } else {
            elevation
        };
        let center = if auto_atc {
            station
        } else if fixture_only {
            Vec3::Z * setup.lift()
        } else if preview {
            focus
        } else if wide {
            vec3(
                -506. + ((zoom - 1.) * 1.85).clamp(0., 1.) * 514.,
                120.,
                205.,
            )
        } else if cabin {
            vec3(
                tip.x * 0.14,
                travel_y * 0.62,
                93. + (tip.z - 115.).max(0.) * 0.35,
            )
        } else if flags & 64 != 0 {
            tip
        } else if let Some((_, lift, _, _)) = flip_anim {
            table.transform_point3(Vec3::Z * (lift * 0.55 - setup.height * 0.35))
        } else {
            // Centre the entire solid when the spindle and machine are hidden.
            // The cutting view leaves headroom for the tool.
            let fraction = if flags & (4 | 32) == 32 { 0.54 } else { 0.35 };
            table.transform_point3(-Vec3::Z * setup.height * fraction)
        };
        let aspect = w as f32 / h as f32;
        let distance = if auto_atc {
            (392. + approach * 470.) * (1.48 / aspect.max(1.)).max(1.)
        } else if fixture_only {
            465.
        } else if preview {
            let size = self.target.as_ref().unwrap().size;
            size.x.max(size.y) * 1.97 + model_height * 0.62
        } else if wide {
            6660. / (aspect / 1.61).min(1.)
        } else if cabin {
            980.
        } else if flags & 64 != 0 {
            (tool_def.diameter * 10.).max(62.)
        } else if let Some((_, lift, _, _)) = flip_anim {
            setup.width.max(setup.depth) * 2.35 + setup.height * 0.85 + lift * 1.35 + 35.
        } else {
            setup.width.max(setup.depth) * 2.06 + setup.height * 0.65 + 25.
        } / zoom
            / if wide { 1. } else { aspect.min(1.) };
        let overview =
            center + vec3(yaw.sin() * el.cos(), -yaw.cos() * el.cos(), el.sin()) * distance;
        let heat = if flags & 8 == 0 || self.sim.program.flip.is_some_and(|f| index <= f) {
            0.
        } else if self.target.is_some() {
            // 0 = steel, 1 = height, 1 + range = signed deviation in mm.
            1. + self.deviation_limit
        } else {
            1.
        };
        let show_columns = heat > 0. || flags & (1 << 22) != 0;
        let dirty = if preview || fixture_only {
            vec![]
        } else {
            if self.show_columns != show_columns {
                self.previous = None;
                self.show_columns = show_columns;
            }
            let mut dirty = self.sim.stock.changed_tiles(self.previous.as_ref());
            if !show_columns {
                let here = contour::Cursor::new(&self.sim);
                if let Some(old) = self.contact_cursor.replace(here) {
                    here.add_tiles(&self.sim, old, &mut dirty);
                }
            }
            dirty
        };
        let current = &self.sim.stock;
        let mode = if show_columns {
            StockView::Columns(self.target.as_ref())
        } else {
            StockView::Surface
        };
        let contour = if !show_columns && !dirty.is_empty() {
            let index = self
                .contours
                .get_or_insert_with(|| contour::Index::new(&self.sim));
            Some(contour::Frame::new(index, &self.sim, state.point))
        } else {
            None
        };
        let changes: Vec<_> = dirty
            .par_iter()
            .map(|&i| (i, stock_mesh(current, i, mode, contour.as_ref())))
            .collect();
        for (i, tile) in changes {
            if i == self.tiles.len() {
                self.tiles.push(Geometry::new(&self.device, tile))
            } else {
                self.tiles[i].update(&self.device, &self.queue, tile)
            }
        }
        if !preview && !dirty.is_empty() {
            self.previous = Some(current.clone());
        }
        let mounted_mesh = loaded
            .and_then(|tool| {
                self.sim
                    .program
                    .magazine
                    .iter()
                    .position(|&slot| slot == tool)
            })
            .map(|slot| magazine::TOOLS + slot);
        if flags & 2 != 0 && self.path_index != index {
            self.meshes[6].update(&self.device, &self.queue, path(&self.sim.program, index));
            self.path_index = index;
        }
        if coolant {
            self.meshes[21].update(
                &self.device,
                &self.queue,
                coolant::spray(setup, current, tool_def, point, t),
            );
        }
        for i in 0..2 {
            let mut eye = overview;
            let (angle, near, far) = if i == 1 {
                (0.74, 0.5, 4000.)
            } else if wide {
                (0.446, 65., 60000.)
            } else if cabin {
                (0.65, 8., 5500.)
            } else {
                (0.65, 1., 5500.)
            };
            let view = if i == 0 {
                Mat4::perspective_rh(angle, aspect, near, far)
                    * Mat4::look_at_rh(eye, center, Vec3::Z)
            } else {
                let focus = if changing {
                    tip + Vec3::Z * (gauge + 5.)
                } else {
                    tip + Vec3::Z * 4.
                };
                eye = if changing {
                    focus + vec3(33., -105., 18.)
                } else {
                    focus + vec3(-0.46, -1., 0.61) * ((tool_def.diameter * 4.5).max(31.))
                };
                Mat4::perspective_rh(0.74, 384. / DETAIL as f32, 0.5, 4000.)
                    * Mat4::look_at_rh(eye, focus, Vec3::Z)
            };
            let scene = Scene {
                lens: [
                    near,
                    far,
                    2. * (angle * 0.5).tan(),
                    if preview || fixture_only || wide {
                        0.
                    } else {
                        current.step.max_element()
                    },
                ],
                view: if i == 0 { shift * view } else { view }.to_cols_array(),
                sun: sun.to_cols_array(),
                eye: eye
                    .extend(if flags & 4 == 0 {
                        0.
                    } else if i == 1 {
                        1.
                    } else if wide {
                        3.
                    } else if cabin {
                        2.
                    } else {
                        1.
                    })
                    .to_array(),
                tip: tip.extend(if coolant { 1. } else { 0. }).to_array(),
                params: [t, heat, setup.height, tool_def.diameter * 0.5],
                axes: [tip.x, -travel_y, tip.z, point.a],
                status: [
                    point.c,
                    if inspecting { 0. } else { m.rpm },
                    progress,
                    if state.alarm.is_some() {
                        -1.
                    } else if m.rpm.abs() > 0.5 && !inspecting {
                        1.
                    } else {
                        0.
                    },
                ],
                models,
                stock_finish: setup.finish(),
            };
            self.queue
                .write_buffer(&self.uniforms[i], 0, bytemuck::bytes_of(&scene));
            if i == 0 {
                self.clip_inverse = (view * table).inverse();
                let clip = view * tip.extend(1.);
                let d = &mut self.data;
                d[32..48].copy_from_slice(&(view * table).to_cols_array().map(f64::from));
                d[..10].copy_from_slice(
                    &[
                        point.pos.x,
                        point.pos.y,
                        point.pos.z,
                        point.a,
                        point.c,
                        yaw,
                        el,
                        clip.x / clip.w * 0.5 + 0.5,
                        0.5 - clip.y / clip.w * 0.5,
                        heat,
                    ]
                    .map(f64::from),
                );
                d[10] = state.time;
                d[11] = m.line as f64;
                d[12] = loaded.map_or(-1., |i| i as f64);
                d[13] = if inspecting { 0. } else { m.rpm as f64 };
                d[14] = if inspecting { 0. } else { state.speed as f64 };
                d[15] = m.kind as f64;
                d[16] = current.removed;
                d[17] = current.initial;
                d[18] = if inspecting { 0. } else { state.mrr };
                d[19] = (m.coolant && !inspecting) as u8 as f64;
                d[20] = m.feed as f64;
                d[21] = dirty.len() as f64;
                d[22] = state.alarm.is_some() as u8 as f64;
                d[23] = index as f64;
                d[24] = d[18] * setup.kc as f64 / 60000.;
                d[25] = d[13].abs() * tool_def.diameter as f64 * std::f64::consts::PI / 1000.;
                d[26] = if d[25] > 0. {
                    d[24] * 60000. / d[25]
                } else {
                    0.
                };
                d[27..30].copy_from_slice(&[tip.x as f64, -travel_y as f64, tip.z as f64]);
                if inspecting || state.alarm.is_some() || state.time >= self.sim.program.total {
                    d[48..58].fill(0.);
                } else {
                    d[48..58].copy_from_slice(&motion::rates(setup, &m, point, state.time));
                }
                d[30] = start.elapsed().as_secs_f64() * 1000.;
            }
        }
        let shadow_flags = flags
            & (4 | 32 | 128 | 256 | (1 << 18) | (1 << 19) | (1 << 20) | (1 << 21) | (255 << 10));
        let cull_bits = u8::from(el < 0.05)
            | (u8::from(show_columns) << 1)
            | (u8::from(wide) << 2)
            | (u8::from(distance < 1110.) << 3)
            | (u8::from(overview.x < -400.) << 4)
            | (u8::from(overview.x > 400.) << 5)
            | (u8::from(overview.y > 298.) << 6)
            | (u8::from(flip_anim.is_some()) << 7);
        let cur_shadow_key = (
            state.time.to_bits(),
            shadow_flags,
            [focus.x.to_bits(), focus.y.to_bits(), focus.z.to_bits()],
            cull_bits,
        );
        let need_shadow = !dirty.is_empty() || self.shadow_key != Some(cur_shadow_key);
        if need_shadow {
            self.shadow_key = Some(cur_shadow_key);
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        for pass_index in [2, 0, 1] {
            let shadow = pass_index == 2;
            if shadow && !need_shadow {
                continue;
            }
            if pass_index == 1 && flags & 16 == 0 {
                continue;
            }
            let attachment = [Some(gpu::RenderPassColorAttachment {
                view: &target.msaa,
                resolve_target: Some(&target.output),
                ops: gpu::Operations {
                    load: if pass_index == 1 {
                        gpu::LoadOp::Load
                    } else {
                        gpu::LoadOp::Clear(gpu::Color {
                            r: 0.032,
                            g: 0.043,
                            b: 0.06,
                            a: 1.,
                        })
                    },
                    store: gpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: None,
                color_attachments: if shadow { &[] } else { &attachment },
                depth_stencil_attachment: Some(gpu::RenderPassDepthStencilAttachment {
                    view: if shadow { &self.shadow } else { &target.depth },
                    depth_ops: Some(gpu::Operations {
                        load: if pass_index == 1 {
                            gpu::LoadOp::Load
                        } else {
                            gpu::LoadOp::Clear(1.)
                        },
                        store: gpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if !shadow {
                if pass_index == 0 {
                    pass.set_viewport(0., 0., w as f32, h as f32, 0., 1.);
                    pass.set_scissor_rect(0, 0, w, h)
                } else {
                    pass.set_viewport(0., h as f32, 384., DETAIL as f32, 0., 1.);
                    pass.set_scissor_rect(0, h, 384, DETAIL)
                }
            }
            pass.set_pipeline(if shadow { &self.depth } else { &self.main });
            pass.set_bind_group(0, &self.bindings[pass_index], &[]);
            for id in 0..machine::COUNT as u32 {
                if id == 5 && loaded.is_none() {
                    continue;
                }
                if id >= magazine::START as u32 {
                    if flags & 4 == 0 || flags & 32 != 0 || pass_index == 1 && !changing {
                        continue;
                    }
                    if id >= magazine::TOOLS as u32 {
                        let slot = id as usize - magazine::TOOLS;
                        let Some(&i) = self.sim.program.magazine.get(slot) else {
                            continue;
                        };
                        if Some(i) == loaded {
                            continue;
                        }
                    }
                }
                if fixture_only && id != 2 && !(show_seats && id == 3 && !shadow) {
                    continue;
                }
                // The inspection floor is not part of the stock. Hide it
                // below the horizon for both CAD and machined-part views.
                if (flags & 4 == 0 && id == 0 && el < 0.05)
                    || (id == 21 && (shadow || !coolant))
                    || (id == 22 && (!wide || pass_index == 1))
                    || matches!(id, 1 | 2 | 7 | 9..=20) && flags & 4 == 0
                    || matches!(id, 4 | 5 | 8) && flags & 32 != 0
                    || id == 6 && (flags & 2 == 0 || shadow || changing)
                    || ((10..=20).contains(&id) && pass_index == 1)
                    || (id == 19 && !wide)
                    || (id >= 17 && shadow && !wide)
                    || (id == 17 && (!wide || distance < 1110.) && overview.x < -400.)
                    || (id == 18 && (!wide || distance < 1110.) && overview.x > 400.)
                    || (matches!(id,10..=12|15..=16|20)
                        && (!wide || distance < 1110.)
                        && overview.y > 298.)
                    || id == 8 && (shadow || inspecting || state.mrr < 0.01 || state.speed < 0.01)
                {
                    continue;
                }
                let buffers = if id == 5 {
                    let Some(slot) = mounted_mesh else { continue };
                    std::slice::from_ref(&self.meshes[slot])
                } else if id == 3 && preview {
                    std::slice::from_ref(self.design.as_ref().unwrap())
                } else if id == 3 && !fixture_only {
                    self.tiles.as_slice()
                } else {
                    std::slice::from_ref(&self.meshes[id as usize])
                };
                let grips = self.turnover.as_ref().filter(|_| id == 2).map(|(g, _)| g);
                for g in buffers.iter().chain(grips) {
                    if g.count == 0 {
                        continue;
                    }
                    pass.set_vertex_buffer(0, g.vertices.slice(..));
                    pass.set_index_buffer(g.indices.slice(..), gpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..g.count, 0, id..id + 1);
                }
            }
        }
        for (pipeline, binding, view) in [
            (&self.contact, &target.contact_binding, &target.visibility),
            (&self.post, &target.post_binding, &target.post_output),
        ] {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("Contact shadows"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::BLACK),
                        store: gpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, binding, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder
    }
}

#[no_mangle]
pub extern "C" fn cnc_create() -> *mut Renderer {
    catch_unwind(Renderer::new)
        .ok()
        .flatten()
        .map_or(std::ptr::null_mut(), |r| Box::into_raw(Box::new(r)))
}
/// # Safety
/// Use one live renderer on one thread. Returned data expires at the next render or destruction.
#[no_mangle]
pub unsafe extern "C" fn cnc_frame(
    ptr: *mut Renderer,
    w: u32,
    h: u32,
    t: f64,
    yaw: f32,
    el: f32,
    zoom: f32,
    flags: u32,
) -> *const u8 {
    catch_unwind(AssertUnwindSafe(|| {
        (*ptr).render(w, h, t, yaw, el, zoom, flags).as_ptr()
    }))
    .unwrap_or(std::ptr::null())
}
/// # Safety
/// Use one live renderer on one thread.
#[no_mangle]
pub unsafe extern "C" fn cnc_enable_gpu(ptr: *mut Renderer) -> u32 {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        catch_unwind(AssertUnwindSafe(|| u32::from((*ptr).enable_gpu()))).unwrap_or(0)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = ptr;
        0
    }
}
/// # Safety
/// Backward-compatible alias for `cnc_enable_gpu`.
#[no_mangle]
pub unsafe extern "C" fn cnc_enable_dxgi(ptr: *mut Renderer) -> u32 {
    cnc_enable_gpu(ptr)
}
/// # Safety
/// Use one live renderer on one thread. Zero-readback GPU presentation path.
#[no_mangle]
pub unsafe extern "C" fn cnc_frame_gpu(
    ptr: *mut Renderer,
    w: u32,
    h: u32,
    t: f64,
    yaw: f32,
    el: f32,
    zoom: f32,
    flags: u32,
) -> u32 {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        catch_unwind(AssertUnwindSafe(|| {
            u32::from((*ptr).render_gpu(w, h, t, yaw, el, zoom, flags))
        }))
        .unwrap_or(0)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (ptr, w, h, t, yaw, el, zoom, flags);
        0
    }
}
/// # Safety
/// Use one live renderer on one thread. Output pointers must be valid.
#[no_mangle]
pub unsafe extern "C" fn cnc_gpu_handles(
    ptr: *const Renderer,
    out_main: *mut usize,
    out_inset: *mut usize,
    out_w: *mut u32,
    out_h: *mut u32,
    out_has_inset: *mut u32,
) {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        if let Some(p) = &(*ptr).presenter {
            *out_main = p.last_main_handle;
            *out_inset = p.last_inset_handle;
            *out_w = p.last_w;
            *out_h = p.last_h;
            *out_has_inset = u32::from(p.last_has_inset);
            return;
        }
    }
    let _ = ptr;
    *out_main = 0;
    *out_inset = 0;
    *out_w = 0;
    *out_h = 0;
    *out_has_inset = 0;
}
#[no_mangle]
pub extern "C" fn cnc_data_count() -> u32 {
    58
}

/// # Safety
/// 32 telemetry values, 16 projection coefficients, 5 TCP rates and 5 accelerations.
/// The renderer must still be alive, with no concurrent writes.
#[no_mangle]
pub unsafe extern "C" fn cnc_data(ptr: *const Renderer) -> *const f64 {
    (*ptr).data.as_ptr()
}
/// # Safety
/// Call once for each successful create, after all reads have finished.
#[no_mangle]
pub unsafe extern "C" fn cnc_destroy(ptr: *mut Renderer) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr))
    }
}

pub mod cam;
pub mod parts;

impl Renderer {
    pub fn command(&mut self, input: &Value) -> Result<Value, String> {
        let action = input["op"].as_str().ok_or("缺少操作")?;
        if action != "status" {
            self.samples = None;
            self.last_view = None;
        }
        let path = || input["path"].as_str().ok_or("缺少文件路径");
        match action {
            "seating" => {
                let t = input["time"].as_f64().ok_or("缺少加工时刻")?;
                let state = self.sim.seek(t);
                let setup = &self.sim.setup;
                let stock = &self.sim.stock;
                // Slot 3 uses tiles for machining and the design mesh for CAD.
                // Its static buffer is reserved for this inspection layer.
                self.meshes[3].update(&self.device, &self.queue, seat_map(setup, stock));
                self.seat_time = Some(state.time);
                return Ok(audit::support(stock, setup));
            }
            "material" => {
                self.sim.setup.change_material(input)?;
                return Ok(json!({"setup":self.sim.setup,
                    "material":self.sim.setup.material_summary(self.sim.stock.initial,self.sim.stock.removed)}));
            }
            "suite" => return audit::suite(),
            "advance_segment" => return self.sim.advance_page(),
            "inspect_all" => {
                let mut result = self.command(&json!({"op":"verify"}))?;
                audit::complete(
                    &self.sim,
                    &self.source,
                    self.target.as_ref(),
                    self.original.as_deref(),
                    &mut result,
                );
                links::propose(&self.sim, &self.source, &mut result, &input["air_from"])?;
                return Ok(result);
            }
            "micro_audit" => {
                if self.sim.seek(f64::MAX).alarm.is_some() {
                    return Err("存在干涉，无法进行微刀复算".into());
                }
                return adaptive::micro(
                    &self.sim,
                    self.target.as_ref().ok_or("需要三维设计模型")?,
                    self.original.as_deref(),
                    &metrology::executed_cuts(&self.sim),
                );
            }
            "adaptive" => {
                if self.sim.seek(f64::MAX).alarm.is_some() {
                    return Err("存在干涉，无法进行局部加密".into());
                }
                return adaptive::report(
                    &self.sim,
                    self.target.as_ref().ok_or("需要三维设计模型")?,
                    self.original.as_deref(),
                );
            }
            "rest_plan" => {
                let target = self.target.as_ref().ok_or("补切需要封闭三维目标")?;
                return rest::preview(
                    &self.sim,
                    target,
                    self.original.as_deref(),
                    &self.source,
                    input,
                );
            }
            "rest_regions" => {
                if self.sim.seek(f64::MAX).alarm.is_some() {
                    return Err("存在报警，无法分析余料".into());
                }
                return solid::rest_regions(
                    self.target.as_ref().ok_or("缺少三维目标")?,
                    &self.sim.stock,
                    &self.sim.setup.tolerance,
                );
            }
            "rest_scope" => return rest::scope(&self.sim, &self.source, input),
            "rest_auto" => {
                return rest::automatic(
                    &self.sim,
                    self.target.as_ref().ok_or("补切需要封闭三维目标")?,
                    self.original.as_deref().ok_or("多方向补切需要原始 STL")?,
                    &self.source,
                    input,
                );
            }
            "section" => {
                let target = self.target.as_ref().ok_or("需要三维设计模型")?;
                let index = input["index"].as_u64().ok_or("缺少剖面位置")? as usize;
                let plane = input["plane"].as_str().ok_or("缺少剖面方向")?;
                let end = self.sim.seek(f64::MAX);
                if end.alarm.is_some() {
                    return Err("存在干涉报警，无法检查终态剖面".into());
                }
                return solid::section(target, &self.sim.stock, plane, index);
            }
            "lateral" => {
                if self.sim.seek(f64::MAX).alarm.is_some() {
                    return Err("存在干涉报警，请先检查程序".into());
                }
                return lateral::report(
                    &self.sim,
                    self.target.as_ref().ok_or("需要三维设计模型")?,
                    self.original.as_deref(),
                );
            }
            "feed_plan" => return feed::preview(&self.sim, &self.source, input),
            "optimize_air" => return air::optimize(&self.sim, &self.source, input),
            "solve_axis" => {
                return ball_cam::solver::solve(
                    &self.sim.setup,
                    self.target.as_ref().ok_or("需要三维目标")?,
                    input,
                )
            }
            // Carry the simulated intervals into a separate rest-machining
            // job. Never promote a cached stock to an inspection result.
            "rest_blank" => {
                let mut replay;
                let s = if input["fine"].as_bool() == Some(true) {
                    if self.sim.custom {
                        return Err("细网格工序必须由原始规则毛坯复算".into());
                    }
                    replay =
                        self.sim
                            .replay_fine(audit::finer(&self.sim.setup)?, &self.source, None)?;
                    &mut replay
                } else {
                    &mut self.sim
                };
                if let Some(alarm) = s.seek(f64::MAX).alarm {
                    return Err(format!("第 {} 行存在报警，无法转序", alarm.line));
                }
                return Ok(
                    json!({"pitch":s.setup.pitch,"blank":s.stock.encode(),"removed":s.stock.removed}),
                );
            }
            "route_plan" => {
                return routing::plan(
                    &self.sim,
                    self.target.as_ref().ok_or("需要三维目标")?,
                    input,
                )
            }
            "sweep_guard" => {
                return ball_cam::guard::audit(
                    &self.sim,
                    self.target.as_ref().ok_or("需要三维目标")?,
                    input["from_line"].as_u64().unwrap_or(1) as usize,
                    input["margin_mm"].as_f64().unwrap_or(0.002),
                )
            }
            "ball_contacts" => {
                return ball_cam::contacts(self.target.as_ref().ok_or("未加载三维设计")?, input)
            }
            "normal_probes" => {
                if self.sim.seek(f64::MAX).alarm.is_some() {
                    return Err("存在干涉报警，无法验收终态".into());
                }
                return metrology::probes(&self.sim, &input["points"], self.original.as_deref());
            }
            "probe" => {
                let get = |k: &str| input[k].as_f64().map(|n| n as f32).ok_or("缺少测点坐标");
                let xy = if input["x"].is_number() {
                    glam::vec2(get("x")?, get("y")?)
                } else {
                    audit::pick(&self.sim.stock, self.clip_inverse, get("u")?, get("v")?)?
                };
                let mut out = self
                    .sim
                    .probe(xy, input["time"].as_f64().unwrap_or(f64::MAX))?;
                if let Some(target) = &self.target {
                    let grid = &self.sim.stock;
                    let at = (xy - grid.origin) / grid.step;
                    let rear = self.sim.program.flip.is_some_and(|f| self.sim.next <= f);
                    if !rear {
                        out["target"] =
                            json!(target.heights[at.y as usize * grid.cols + at.x as usize]);
                    }
                    out["target_ranges"] = solid::column(target, xy, grid.floor, rear);
                }
                return Ok(out);
            }
            "refine" => {
                self.sim.seek(f64::MAX);
                return audit::refine_target(&self.sim, &self.source, self.original.as_deref());
            }
            "geometry" => {
                return Ok(
                    json!({"stl":self.original.as_ref().filter(|bytes|bytes.len()<=42_000_000).map(|bytes|STANDARD.encode(bytes)),"blank":self.sim.custom.then(||self.sim.blank().encode()),"surface":self.target.as_ref().map(|t|t.encode()),"size":self.target.as_ref().map(|t|t.size.to_array())}),
                )
            }
            "status" => return Ok(json!({"alarm":self.sim.blocked})),
            "tool_station" => {
                let t = input["time"].as_f64().ok_or("缺少换刀时刻")?;
                let state = self.sim.seek(t);
                return Ok(magazine::station(&self.sim, &state));
            }
            "export" => {
                if let Some(time) = input["time"].as_f64() {
                    self.sim.seek(time);
                }
                let out = std::path::Path::new(path()?);
                let surface = input["surface"] == true;
                let n = if surface {
                    let index = self
                        .contours
                        .get_or_insert_with(|| contour::Index::new(&self.sim));
                    let frame = contour::Frame::new(index, &self.sim, self.sim.current_point());
                    export_with_contour(&self.sim.stock, out, Some(&frame))?
                } else {
                    export_stl(&self.sim.stock, out)?
                };
                return Ok(json!({"triangles":n,"surface":surface}));
            }
            "verify" => {
                let start = std::time::Instant::now();
                let end = self.sim.seek(f64::MAX);
                let step = if let Some(stl) = self.original.as_deref() {
                    cad::gauges(&mut self.sim, stl)?
                } else {
                    None
                };
                let diff = self
                    .target
                    .as_ref()
                    .map(|t| t.check(&self.sim.stock, &self.sim.setup.tolerance));
                let ((solid, directional), ((process, routing), sup)) = rayon::join(
                    || {
                        let solid = self.target.as_ref().map(|t| solid::inspect(t, &self.sim));
                        let directional = self
                            .target
                            .as_ref()
                            .filter(|_| solid.as_ref().is_some_and(|v| v["available"] == true))
                            .map(|t| metrology::report(&self.sim, t, self.original.as_deref()));
                        (solid, directional)
                    },
                    || {
                        rayon::join(
                            || {
                                rayon::join(
                                    || self.sim.cutting_summary(),
                                    || {
                                        self.target.as_ref().zip(self.original.as_deref()).and_then(
                                            |(t, stl)| {
                                                routing::evidence(&self.sim, &self.source, t, stl)
                                            },
                                        )
                                    },
                                )
                            },
                            || audit::support(&self.sim.stock, &self.sim.setup),
                        )
                    },
                );
                if let Some(info) = &diff {
                    let extreme = info.values.0.abs().max(info.values.1);
                    self.deviation_limit = (extreme * 20.).ceil().max(1.) / 20.;
                }
                return Ok(
                    json!({"step":step,"time":end.time,"removed":self.sim.stock.removed,"alarm":end.alarm,
                        "deviation":diff.as_ref().map(|d|d.values),
                          "profile":diff.as_ref().map(|d|json!({
                            "rms":d.rms,"points":d.count,"deep":d.too_deep,"high":d.too_high,
                            "within":d.count-d.too_deep-d.too_high,
                            "limits":&self.sim.setup.tolerance})),
                        "solid":solid,"normal":directional,"process":process,
                        "routing":routing,
                        "rotary":audit::rotary(&self.sim),
                        "material":self.sim.setup.material_summary(self.sim.stock.initial,self.sim.stock.removed),
                        "support":sup,
                        "over_at":diff.as_ref().and_then(|d|d.low),
                        "left_at":diff.as_ref().and_then(|d|d.high),
                        "ms":start.elapsed().as_secs_f64()*1000.}),
                );
            }
            _ => (),
        }
        let mut control = None;
        let mut original = None;
        let mut target = None;
        let mut blank = None;
        let mut part = None;
        let mut optimized = false;
        let (mut setup, code) = if action == "workpiece" {
            let item = workpieces::PARTS
                .iter()
                .find(|v| Some(v.key) == input["key"].as_str())
                .ok_or("零件不存在")?;
            let (mut setup, mut code, preform) = workpieces::prepare(item)?;
            if input["optimized"] == true {
                optimized = workpieces::enhance(item, &mut setup, &mut code)?;
                if optimized && input["hl_parent"] != true {
                    workpieces::repair(item, &mut setup, &mut code)?;
                }
            }
            setup.material = item.material.into();
            blank = preform;
            original = Some(item.surface.to_vec());
            part = Some(item);
            (setup, code)
        } else if action == "example" {
            let id = input["id"].as_u64().unwrap_or(0) as usize;
            if id >= parts::CATALOG.len() {
                return Err("示例不存在".into());
            }
            original = cad::design(id)
                .map(|d| d.mesh)
                .or_else(|| parts::rotary_reference(id))
                .map(<[u8]>::to_vec);
            if input["control"] == true {
                let (s, code, title) = cad::control(id).ok_or("该试件没有错刀对照")?;
                control = Some(title);
                (s, code)
            } else {
                parts::example(id)
            }
        } else {
            let mut setup: program::Setup = serde_json::from_value(input["setup"].clone())
                .map_err(|e| format!("设置格式有误：{e}"))?;
            setup.resolve_material()?;
            setup.validate()?;
            let code = match action {
                "blank" => {
                    let file = std::path::Path::new(path()?);
                    if std::fs::metadata(file).map_err(|e| e.to_string())?.len() > 200_000_000 {
                        return Err("STL 毛坯超过 200 MB".into());
                    }
                    blank = Some(cam::import_stock(
                        &std::fs::read(file).map_err(|e| e.to_string())?,
                        &mut setup,
                    )?);
                    input["code"].as_str().ok_or("缺少程序")?.to_owned()
                }
                "cam" | "reference" | "solid_cam" => {
                    let grid = stock::Stock::new(&setup);
                    let path = std::path::Path::new(path()?);
                    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 100_000_000 {
                        return Err("STL 超过 100 MB".into());
                    }
                    let data = std::fs::read(path).map_err(|e| e.to_string())?;
                    let stl = cam::Target::read(&data, &setup, &grid)?;
                    original = Some(data);
                    let pass = |v: &Value| {
                        serde_json::from_value::<cam::Pass>(v.clone())
                            .map_err(|_| "请检查刀具、行距和切削参数")
                    };
                    let finish = if input["finish"].is_null() {
                        None
                    } else {
                        Some(pass(&input["finish"])?)
                    };
                    if action == "solid_cam" {
                        solid::closed(&stl)?;
                    }
                    let nc = if matches!(action, "reference" | "solid_cam") {
                        input["code"].as_str().ok_or("缺少程序文本")?.to_owned()
                    } else {
                        stl.generate(&setup, &grid, pass(input)?, finish)?
                    };
                    let nc = if action == "solid_cam" && !input["ball_finish"].is_null() {
                        ball_cam::append(&stl, &mut setup, &nc, &input["ball_finish"])?
                    } else {
                        nc
                    };
                    target = Some(stl);
                    nc
                }
                "load" => input["code"].as_str().ok_or("缺少程序文本")?.to_owned(),
                _ => return Err("未知操作".into()),
            };
            (setup, code)
        };
        setup.resolve_material()?;
        // Parse before replacing the live state; a failed edit must leave the last job intact.
        if input["retain"] == true {
            let old = &self.sim.setup;
            let compatible = setup.width == old.width
                && setup.depth == old.depth
                && setup.height == old.height
                && setup.pitch == old.pitch
                && setup.round == old.round;
            if self.sim.custom {
                if !compatible {
                    return Err("STL 毛坯已锁定尺寸与网格。请先切换为规则毛坯，再调整参数".into());
                }
                blank = Some(self.sim.blank().clone());
            }
            if input["keep_target"] == true {
                original = self.original.clone();
                if compatible {
                    target = self.target.clone();
                } else if let Some(bytes) = &original {
                    target = Some(cam::Target::read(
                        bytes,
                        &setup,
                        &stock::Stock::new(&setup),
                    )?);
                } else {
                    return Err("目标 STL 未嵌入，请重新载入原始模型或取消保留几何".into());
                }
            }
        }
        if let Some(text) = input["geometry"]["blank"].as_str() {
            blank = Some(stock::Stock::decode(&setup, text)?);
        }
        let sim = if input["segmented"] == true {
            if action != "load" || blank.is_some() || input["retain"] == true {
                return Err("分段执行需要完整程序与原始规则毛坯".into());
            }
            Simulation::segmented(setup, &code)?
        } else {
            Simulation::with_stock(setup, &code, blank)?
        };
        if matches!(action, "example" | "workpiece") {
            if let Some(data) = &original {
                target = Some(cam::Target::read(data, &sim.setup, &sim.stock)?);
            }
        }
        if let Some(text) = input["geometry"]["surface"].as_str() {
            let dim = serde_json::from_value(input["geometry"]["size"].clone())
                .map_err(|_| "目标尺寸错误")?;
            target = Some(cam::Target::decode(
                &sim.stock,
                text,
                dim,
                sim.setup.height,
            )?);
        }
        if let Some(encoded) = input["geometry"]["stl"].as_str() {
            let bytes = STANDARD.decode(encoded).map_err(|_| "无法读取内嵌 STL")?;
            let surface = cam::Target::read(&bytes, &sim.setup, &sim.stock)?;
            if target
                .as_ref()
                .is_none_or(|old| old.size != surface.size || old.heights != surface.heights)
            {
                return Err("工程的原始 STL 与已存目标表面不一致".into());
            }
            target = Some(surface);
            original = Some(bytes);
        }
        if part.is_none() {
            part = original
                .as_deref()
                .and_then(|stl| workpieces::PARTS.iter().find(|p| p.surface == stl));
        }
        let design = target
            .as_ref()
            .filter(|t| !t.facets.is_empty() && t.facets.len() <= 350_000)
            .map(|t| Geometry::new(&self.device, design_mesh(&t.facets, WORKPIECE_CAD)));
        let prog = &sim.program;
        let mut lines = vec![];
        let mut last = 0;
        for m in &prog.moves {
            if m.line != last {
                lines.push((m.line, m.start));
                last = m.line;
            }
        }
        let flip = prog.flip.map(|i| prog.moves[i].end);
        let flip_window = prog.flip.map(|i| {
            let fm = &prog.moves[i];
            json!({"start": fm.start, "end": fm.end, "line": fm.line})
        });
        let response = json!({"execution":sim.execution(),"timeline":motion::timeline(prog,&code),"optimized":optimized,"changes":prog.changes,"magazine":prog.magazine,
            "materials":material::PRESETS,"workpieces":workpieces::PARTS,"part":part,"design":design.is_some(),"flip":flip,"flip_window":flip_window,
            "control":control,"catalog":parts::CATALOG,"setup":sim.setup,"code":code,"total":prog.total,"segments":prog.moves.len(),
            "lines":lines,"length":prog.length,"rapid":prog.rapid_length,"cols":sim.stock.cols,
            "rows":sim.stock.rows,"custom":sim.custom,"model":target.as_ref().map(|s|s.size.to_array()),"ended":prog.ended});
        self.meshes[2] = Geometry::new(&self.device, fixture(&sim.setup));
        self.turnover = None;
        self.meshes[magazine::START + 2] =
            Geometry::new(&self.device, magazine::rotor(prog, &sim.setup));
        for slot in 0..atc::POCKETS {
            let item = prog
                .magazine
                .get(slot)
                .map_or_else(Mesh::default, |&j| tool(&sim.setup.tools[j]));
            self.meshes[magazine::TOOLS + slot] = Geometry::new(&self.device, item);
        }
        self.sim = sim;
        self.contours = None;
        self.contact_cursor = None;
        self.source = code;
        self.original = original;
        self.design = design;
        // Keep closed facets for full-depth inspection and for subsequent
        // edits that retain the CAD. Height samples cannot reconstruct voids.
        self.target = target;
        self.deviation_limit = 1.;
        self.tiles.clear();
        self.previous = None;
        self.seat_time = None;
        self.path_index = usize::MAX;
        self.shadow_key = None;
        Ok(response)
    }
}
/// # Safety
/// Use a live renderer from its owning thread. Input must be valid for len bytes.
/// Read the returned NUL-terminated UTF-8 JSON before the next command.
#[no_mangle]
pub unsafe extern "C" fn cnc_command(
    ptr: *mut Renderer,
    input: *const u8,
    len: usize,
) -> *const u8 {
    let r = &mut *ptr;
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<Value, String> {
        if len > 80_000_000 {
            return Err("请求超过容量限制".into());
        }
        let value = serde_json::from_slice(std::slice::from_raw_parts(input, len))
            .map_err(|e| e.to_string())?;
        r.command(&value)
    }));
    let v = match result {
        Ok(Ok(x)) => x,
        Ok(Err(e)) => json!({"error":e}),
        Err(_) => json!({"error":"内核异常，已中止操作"}),
    };
    r.reply = v.to_string().into_bytes();
    r.reply.push(0);
    r.reply.as_ptr()
}

fn smoothstep(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// 5-stage physical workpiece flip-over transform during `AXIS_FLIP_X`:
/// - 0.00..0.10: unlock / release fixture
/// - 0.10..0.24: lift straight up clear of fixture & table
/// - 0.24..0.76: rotate smoothly 0° -> 180° around workpiece X-axis center `(0, 0, -height/2)`
/// - 0.76..0.92: lower squarely back onto fixture seat
/// - 0.92..1.00: re-clamp & verify datum (at u=1.0, transform equals `Stock::flip_x` exactly)
fn flip_pose(u: f32, depth: f32, height: f32, guided: bool) -> (f32, f32, Mat4) {
    let lift_max = if guided {
        turnover::lift(depth, height)
    } else {
        (depth * 0.55 + height * 0.45).max(48.)
    };
    let lift = if u < 0.10 {
        0.
    } else if u < 0.24 {
        smoothstep((u - 0.10) / 0.14) * lift_max
    } else if u < 0.76 {
        lift_max
    } else if u < 0.92 {
        (1. - smoothstep((u - 0.76) / 0.16)) * lift_max
    } else {
        0.
    };
    let angle = smoothstep((u - 0.24) / 0.52) * std::f32::consts::PI;
    let half_h = height * 0.5;
    let xform = Mat4::from_translation(Vec3::Z * (lift - half_h))
        * Mat4::from_rotation_x(angle)
        * Mat4::from_translation(Vec3::Z * half_h);
    (lift, angle, xform)
}

#[cfg(test)]
mod shader_layout_tests {
    use super::flip_pose;
    use crate::machine;
    use glam::vec3;

    #[test]
    fn metal_wgsl_model_array_matches_machine_count() {
        let wgsl = include_str!("metal.wgsl");
        let expected = format!("models:array<mat4x4f,{}>,", machine::COUNT);
        assert!(
            wgsl.contains(&expected),
            "metal.wgsl Scene.models array size out of sync with machine::COUNT ({})",
            machine::COUNT
        );
    }

    #[test]
    fn flip_pose_matches_stock_flip_x_at_completion() {
        let (lift0, ang0, m0) = flip_pose(0.0, 66.0, 31.0, false);
        assert_eq!(lift0, 0.0);
        assert_eq!(ang0, 0.0);
        assert!((m0.transform_point3(vec3(10., 12., -5.)) - vec3(10., 12., -5.)).length() < 1e-4);

        let (lift_mid, ang_mid, _) = flip_pose(0.5, 66.0, 31.0, false);
        assert!(lift_mid >= 48.0, "workpiece must clear fixture at mid-flip");
        assert!((ang_mid - std::f32::consts::FRAC_PI_2).abs() < 1e-4);

        let (lift1, ang1, m1) = flip_pose(1.0, 66.0, 31.0, false);
        assert_eq!(lift1, 0.0);
        assert!((ang1 - std::f32::consts::PI).abs() < 1e-4);
        // Stock::flip_x maps (x, y, z) -> (x, -y, -height - z)
        let p = vec3(10., 12., -5.);
        let expected = vec3(10., -12., -31.0 - (-5.));
        assert!((m1.transform_point3(p) - expected).length() < 1e-4);
    }
}
