//! The offscreen renderer: engine pass(es) into a linear HDR target, then
//! feedback, bloom and tone mapping into an 8-bit gamma-encoded output
//! texture that the editor displays and the headless renderer reads back.
//!
//! Resource bounds (TDD §5.1): the internal target is the viewport times the
//! tier's render scale, capped at 3840×2160 and the adapter's limit; bloom
//! runs at a quarter of that. Targets are recreated only when the size
//! changes (coalesced by the caller) and dropped as a whole. Pipelines are
//! compiled once per engine, never per frame; a kernel that fails to
//! compile is reported and that engine draws nothing.

use crate::gpu::{GpuContext, GpuError};
use bytemuck::{Pod, Zeroable};
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use sg_geometry::driver::SceneDriver;
use sg_geometry::engines::{AttrFormat, Blend, Engine, PassSpec, QualityLimits};
use sg_geometry::uniforms::{FrameUniforms, FRAME_UNIFORMS_SIZE};
use std::collections::HashMap;
use std::sync::Arc;

/// Largest internal render target.
pub const MAX_WIDTH: u32 = 3840;
pub const MAX_HEIGHT: u32 = 2160;
/// Output (display / PNG) format: gamma-encoded 8-bit.
pub const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Bytes of the palette transfer table (binding 1 of the frame group).
pub const LUT_BYTES: u64 = (sg_geometry::palette::LUT_SIZE * 16) as u64;

pub const POST_WGSL: &str = include_str!("../shaders/post.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, Default)]
struct PostUniforms {
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
    _pad: [f32; 4],
}

/// What one rendered frame did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInfo {
    pub scene: SceneId,
    pub variant: usize,
    /// Internal render size.
    pub internal: (u32, u32),
    /// Output size.
    pub output: (u32, u32),
    /// `false` when the scene has no engine in this build (nothing drawn).
    pub drawn: bool,
}

struct EnginePipelines {
    passes: Vec<(PassSpec, wgpu::RenderPipeline)>,
}

#[derive(Default)]
struct SlotBuffers {
    version: Option<u64>,
    vertices: Option<(wgpu::Buffer, u32)>,
    indices: Option<(wgpu::Buffer, u32)>,
    instances: Option<(wgpu::Buffer, u32)>,
}

struct Targets {
    internal: (u32, u32),
    output: (u32, u32),
    hdr: wgpu::Texture,
    hdr_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    acc: [wgpu::TextureView; 2],
    bloom: [wgpu::TextureView; 2],
    output_tex: wgpu::Texture,
    output_view: wgpu::TextureView,
    /// feedback: scene + acc[1-i] -> acc[i]
    fb_groups: [wgpu::BindGroup; 2],
    /// bright: acc[i] -> bloom[0]
    bright_groups: [wgpu::BindGroup; 2],
    blur_h: wgpu::BindGroup,
    blur_v: wgpu::BindGroup,
    /// composite: acc[i] + bloom[0]
    composite_groups: [wgpu::BindGroup; 2],
}

struct PostPipelines {
    feedback: wgpu::RenderPipeline,
    bright: wgpu::RenderPipeline,
    blur_h: wgpu::RenderPipeline,
    blur_v: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
}

/// Renderer of one plugin instance (or of the headless tool).
pub struct Renderer {
    gpu: Arc<GpuContext>,
    frame_buf: wgpu::Buffer,
    post_buf: wgpu::Buffer,
    frame_bgl: wgpu::BindGroupLayout,
    frame_group: wgpu::BindGroup,
    lut_buf: wgpu::Buffer,
    /// Effective palette whose table is in `lut_buf`.
    lut_palette: Option<u32>,
    post_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    engine_layout: wgpu::PipelineLayout,
    post: PostPipelines,
    engines: HashMap<SceneId, Result<EnginePipelines, String>>,
    targets: Option<Targets>,
    slots: Vec<SlotBuffers>,
    slot_owner: Option<(SceneId, usize, u32, u64)>,
    driver: SceneDriver,
    /// Index of the accumulation texture written last.
    acc_index: usize,
    feedback_valid: bool,
    last_epoch: Option<u64>,
    probe: bool,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer").field("gpu", &self.gpu.summary).finish()
    }
}

fn wgpu_format(f: AttrFormat) -> wgpu::VertexFormat {
    match f {
        AttrFormat::F32x2 => wgpu::VertexFormat::Float32x2,
        AttrFormat::F32x3 => wgpu::VertexFormat::Float32x3,
        AttrFormat::F32x4 => wgpu::VertexFormat::Float32x4,
    }
}

fn blend_state(b: Blend) -> Option<wgpu::BlendState> {
    match b {
        Blend::Replace => None,
        Blend::Additive => Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        }),
        Blend::Alpha => Some(wgpu::BlendState::ALPHA_BLENDING),
    }
}

impl Renderer {
    pub fn new(gpu: Arc<GpuContext>) -> Result<Renderer, GpuError> {
        let device = &gpu.device;
        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame uniforms"),
            size: FRAME_UNIFORMS_SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let post_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post uniforms"),
            size: std::mem::size_of::<PostUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The palette transfer table: 256 × vec4, uploaded only when the
        // selected map changes (a uniform buffer, so it works on every
        // backend, the GL downlevel one included).
        let lut_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("palette table"),
            size: LUT_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[uniform_entry(0), uniform_entry(1)],
        });
        let frame_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &frame_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: frame_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: lut_buf.as_entire_binding() },
            ],
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let engine_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("engine"),
            bind_group_layouts: &[Some(&frame_bgl)],
            immediate_size: 0,
        });
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&post_bgl)],
            immediate_size: 0,
        });
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device
            .create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("post"), source: wgpu::ShaderSource::Wgsl(POST_WGSL.into()) });
        let hdr = gpu.caps.hdr_format;
        let mk = |fs: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&post_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_post"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let post = PostPipelines {
            feedback: mk("fs_feedback", hdr),
            bright: mk("fs_bright", hdr),
            blur_h: mk("fs_blur_h", hdr),
            blur_v: mk("fs_blur_v", hdr),
            composite: mk("fs_composite", OUTPUT_FORMAT),
        };
        if let Some(e) = block_on_scope(scope) {
            return Err(GpuError::Validation(format!("post-processing shaders: {e}")));
        }
        Ok(Renderer {
            gpu,
            frame_buf,
            post_buf,
            frame_bgl,
            frame_group,
            lut_buf,
            lut_palette: None,
            post_bgl,
            sampler,
            engine_layout,
            post,
            engines: HashMap::new(),
            targets: None,
            slots: Vec::new(),
            slot_owner: None,
            driver: SceneDriver::new(),
            acc_index: 0,
            feedback_valid: false,
            last_epoch: None,
            probe: false,
        })
    }

    pub fn gpu(&self) -> &Arc<GpuContext> {
        &self.gpu
    }

    /// The frame uniform bind group layout (for tests).
    pub fn frame_layout(&self) -> &wgpu::BindGroupLayout {
        &self.frame_bgl
    }

    /// Compiles (once) the pipelines of `scene`. Returns the error text if
    /// the kernel does not compile or validate.
    pub fn prepare(&mut self, scene: SceneId) -> Result<(), String> {
        if !self.engines.contains_key(&scene) {
            let r = self.build_engine(scene);
            self.engines.insert(scene, r);
        }
        match &self.engines[&scene] {
            Ok(_) => Ok(()),
            Err(e) => Err(e.clone()),
        }
    }

    fn build_engine(&self, scene: SceneId) -> Result<EnginePipelines, String> {
        let source = sg_geometry::shader_source(scene).ok_or_else(|| format!("{} has no kernel in this build", scene.name()))?;
        let specs: Vec<PassSpec> = match sg_geometry::engines::create(scene, 0, 0) {
            Some(e) => e.passes().to_vec(),
            None => return Err(format!("{} has no engine in this build", scene.name())),
        };
        let device = &self.gpu.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(scene.name()),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        // The render pass carries a depth attachment when any pass of the
        // engine uses depth, and then every pipeline must declare its format
        // (passes that do not use it compare Always and do not write).
        let any_depth = specs.iter().any(|s| s.depth_test || s.depth_write);
        let mut passes = Vec::new();
        for spec in specs {
            let vattrs: Vec<wgpu::VertexAttribute> = spec
                .vertex_attrs
                .iter()
                .map(|(f, off, loc)| wgpu::VertexAttribute { format: wgpu_format(*f), offset: *off, shader_location: *loc })
                .collect();
            let iattrs: Vec<wgpu::VertexAttribute> = spec
                .instance_attrs
                .iter()
                .map(|(f, off, loc)| wgpu::VertexAttribute { format: wgpu_format(*f), offset: *off, shader_location: *loc })
                .collect();
            let mut buffers = Vec::new();
            if spec.vertex_stride > 0 {
                buffers.push(Some(wgpu::VertexBufferLayout {
                    array_stride: spec.vertex_stride,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &vattrs,
                }));
            }
            if spec.instance_stride > 0 {
                buffers.push(Some(wgpu::VertexBufferLayout {
                    array_stride: spec.instance_stride,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &iattrs,
                }));
            }
            let depth_stencil = if any_depth {
                Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(spec.depth_write),
                    depth_compare: Some(if spec.depth_test { wgpu::CompareFunction::LessEqual } else { wgpu::CompareFunction::Always }),
                    stencil: Default::default(),
                    bias: Default::default(),
                })
            } else {
                None
            };
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(spec.fs_entry),
                layout: Some(&self.engine_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(spec.vs_entry),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(spec.fs_entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.gpu.caps.hdr_format,
                        blend: blend_state(spec.blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
                depth_stencil,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            });
            passes.push((spec, pipeline));
        }
        if let Some(e) = block_on_scope(scope) {
            return Err(format!("{}: {e}", scene.name()));
        }
        Ok(EnginePipelines { passes })
    }

    /// Switches the kernels to probe output (raw geometric quantities in the
    /// HDR target; tests only).
    pub fn set_probe(&mut self, on: bool) {
        self.probe = on;
    }

    /// Drops the accumulated feedback (scene reset, resize, pause reset).
    pub fn reset_feedback(&mut self) {
        self.feedback_valid = false;
    }

    /// Forgets the engine state and the feedback, so the next frame starts
    /// a scene from its seed even when its (scene, variant, seed, epoch) key
    /// equals the previous run's. Used between independent offline runs on
    /// one renderer; pipelines are kept.
    pub fn reset_scene_state(&mut self) {
        self.driver = SceneDriver::new();
        self.last_epoch = None;
        self.feedback_valid = false;
    }

    fn ensure_targets(&mut self, output: (u32, u32), scale: f32) {
        let cap = self.gpu.caps.max_texture;
        let ow = output.0.clamp(1, MAX_WIDTH.min(cap));
        let oh = output.1.clamp(1, MAX_HEIGHT.min(cap));
        let iw = ((ow as f32 * scale).round() as u32).clamp(1, ow);
        let ih = ((oh as f32 * scale).round() as u32).clamp(1, oh);
        if let Some(t) = &self.targets {
            if t.internal == (iw, ih) && t.output == (ow, oh) {
                return;
            }
        }
        // Old targets are released here, before the new ones are made.
        self.targets = None;
        self.feedback_valid = false;
        let device = &self.gpu.device;
        let hdr_format = self.gpu.caps.hdr_format;
        let tex = |label: &str, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let rt = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let hdr = tex("scene hdr", iw, ih, hdr_format, rt | wgpu::TextureUsages::COPY_SRC);
        let depth = tex("depth", iw, ih, DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let acc = [tex("acc0", iw, ih, hdr_format, rt), tex("acc1", iw, ih, hdr_format, rt)];
        let (bw, bh) = ((iw / 4).max(1), (ih / 4).max(1));
        let bloom = [tex("bloom0", bw, bh, hdr_format, rt), tex("bloom1", bw, bh, hdr_format, rt)];
        let output_tex = tex("output", ow, oh, OUTPUT_FORMAT, rt | wgpu::TextureUsages::COPY_SRC);
        let v = |t: &wgpu::Texture| t.create_view(&Default::default());
        let hdr_view = v(&hdr);
        let acc_v = [v(&acc[0]), v(&acc[1])];
        let bloom_v = [v(&bloom[0]), v(&bloom[1])];
        let group = |a: &wgpu::TextureView, b: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post"),
                layout: &self.post_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.post_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(a) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(b) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            })
        };
        let fb_groups = [group(&hdr_view, &acc_v[1]), group(&hdr_view, &acc_v[0])];
        let bright_groups = [group(&acc_v[0], &acc_v[0]), group(&acc_v[1], &acc_v[1])];
        let blur_h = group(&bloom_v[0], &bloom_v[0]);
        let blur_v = group(&bloom_v[1], &bloom_v[1]);
        let composite_groups = [group(&acc_v[0], &bloom_v[0]), group(&acc_v[1], &bloom_v[0])];
        self.targets = Some(Targets {
            internal: (iw, ih),
            output: (ow, oh),
            hdr,
            hdr_view,
            depth_view: v(&depth),
            acc: acc_v,
            bloom: bloom_v,
            output_view: v(&output_tex),
            output_tex,
            fb_groups,
            bright_groups,
            blur_h,
            blur_v,
            composite_groups,
        });
    }

    fn upload_slots(&mut self, engine: &dyn Engine, key: (SceneId, usize, u32, u64)) {
        if self.slot_owner != Some(key) {
            self.slots.clear();
            self.slot_owner = Some(key);
        }
        let device = &self.gpu.device;
        let queue = &self.gpu.queue;
        let max_slot = engine.passes().iter().filter_map(|p| p.slot).max();
        let Some(max_slot) = max_slot else { return };
        while self.slots.len() <= max_slot {
            self.slots.push(SlotBuffers::default());
        }
        for i in 0..=max_slot {
            let Some(data) = engine.slot(i) else { continue };
            let slot = &mut self.slots[i];
            if slot.version == Some(data.version) {
                continue;
            }
            upload(
                device,
                queue,
                &mut slot.vertices,
                bytemuck::cast_slice(&data.vertices),
                wgpu::BufferUsages::VERTEX,
                data.vertices.len() as u32,
            );
            upload(
                device,
                queue,
                &mut slot.indices,
                bytemuck::cast_slice(&data.indices),
                wgpu::BufferUsages::INDEX,
                data.indices.len() as u32,
            );
            upload(
                device,
                queue,
                &mut slot.instances,
                bytemuck::cast_slice(&data.instances),
                wgpu::BufferUsages::VERTEX,
                data.instances.len() as u32,
            );
            slot.version = Some(data.version);
        }
    }

    /// Renders one frame of `vs` for an output of `width`×`height` pixels.
    pub fn render(&mut self, vs: &VisualState, limits: &QualityLimits, width: u32, height: u32) -> Result<FrameInfo, GpuError> {
        self.gpu.check()?;
        self.ensure_targets((width, height), limits.render_scale);
        if self.last_epoch != Some(vs.scene_epoch) {
            self.last_epoch = Some(vs.scene_epoch);
            self.feedback_valid = false;
        }
        let ready = self.prepare(vs.scene).is_ok();
        let (internal, output) = {
            let t = self.targets.as_ref().ok_or_else(|| GpuError::Validation("no render targets".into()))?;
            (t.internal, t.output)
        };
        let mut drawn = false;
        let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        // Engine passes.
        let updated = if ready { self.driver.update(vs, limits, internal.0, internal.1).is_some() } else { false };
        if updated {
            let key = (vs.scene, vs.variant, vs.seed, vs.scene_epoch);
            // Split borrows: the driver owns the engine, the renderer the buffers.
            let driver = std::mem::take(&mut self.driver);
            if let Some(engine) = driver.engine() {
                self.upload_slots(engine, key);
            }
            let mut u = *driver.uniforms();
            if self.probe {
                u.extra[sg_geometry::uniforms::PROBE_SLOT][0] = 1.0;
            }
            self.gpu.queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&u));
            // The transfer table, rebuilt only when the selected map changes.
            let pal = vs.controls.palette;
            if self.lut_palette != Some(pal) {
                if let Some((table, _)) = sg_geometry::palette::lut(pal) {
                    self.gpu.queue.write_buffer(&self.lut_buf, 0, bytemuck::cast_slice(&table));
                }
                self.lut_palette = Some(pal);
            }
            self.driver = driver;
        }
        {
            let t = self.targets.as_ref().ok_or_else(|| GpuError::Validation("no render targets".into()))?;
            let needs_depth = updated
                && self
                    .engines
                    .get(&vs.scene)
                    .is_some_and(|e| e.as_ref().is_ok_and(|p| p.passes.iter().any(|(s, _)| s.depth_test || s.depth_write)));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("engine"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.hdr_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: needs_depth.then_some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if updated {
                if let Some(Ok(p)) = self.engines.get(&vs.scene) {
                    pass.set_bind_group(0, &self.frame_group, &[]);
                    for (spec, pipeline) in &p.passes {
                        pass.set_pipeline(pipeline);
                        match spec.slot {
                            None => {
                                pass.draw(0..3, 0..1);
                                drawn = true;
                            }
                            Some(i) => {
                                let Some(slot) = self.slots.get(i) else { continue };
                                drawn |= draw_slot(&mut pass, spec, slot);
                            }
                        }
                    }
                }
            }
        }
        // Post.
        let t = self.targets.as_ref().ok_or_else(|| GpuError::Validation("no render targets".into()))?;
        let c = &vs.controls;
        let i = 1 - self.acc_index;
        // No history after a reset or resize: the first frame is the scene alone.
        let feedback = if self.feedback_valid { c.feedback.clamp(0.0, 0.92) } else { 0.0 };
        let post = PostUniforms {
            a: [2f64.powf(c.exposure_ev) as f32, (c.bloom * 0.6) as f32, feedback as f32, vs.fade as f32],
            b: [1.0 / internal.0 as f32, 1.0 / internal.1 as f32, (vs.frame % 4096) as f32, (vs.seed % 997) as f32],
            c: [1.0, 0.18, 1.0 / 255.0, 0.0],
            _pad: [0.0; 4],
        };
        self.gpu.queue.write_buffer(&self.post_buf, 0, bytemuck::bytes_of(&post));
        let full = |enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, pipe: &wgpu::RenderPipeline, group: &wgpu::BindGroup| {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(pipe);
            p.set_bind_group(0, group, &[]);
            p.draw(0..3, 0..1);
        };
        full(&mut encoder, &t.acc[i], &self.post.feedback, &t.fb_groups[i]);
        full(&mut encoder, &t.bloom[0], &self.post.bright, &t.bright_groups[i]);
        full(&mut encoder, &t.bloom[1], &self.post.blur_h, &t.blur_h);
        full(&mut encoder, &t.bloom[0], &self.post.blur_v, &t.blur_v);
        full(&mut encoder, &t.output_view, &self.post.composite, &t.composite_groups[i]);
        self.gpu.queue.submit([encoder.finish()]);
        self.acc_index = i;
        self.feedback_valid = true;
        self.gpu.check()?;
        Ok(FrameInfo { scene: vs.scene, variant: vs.variant, internal, output, drawn: drawn && updated })
    }

    /// The output texture (gamma-encoded `Rgba8Unorm`), if rendered.
    pub fn output_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|t| &t.output_view)
    }

    pub fn output_size(&self) -> Option<(u32, u32)> {
        self.targets.as_ref().map(|t| t.output)
    }

    /// Uniforms of the last frame (recorded by tests and the headless tool).
    pub fn last_uniforms(&self) -> &FrameUniforms {
        self.driver.uniforms()
    }

    /// Reads the output back as tightly packed RGBA8 rows (top row first).
    pub fn read_output(&self) -> Result<(u32, u32, Vec<u8>), GpuError> {
        let t = self.targets.as_ref().ok_or_else(|| GpuError::Validation("nothing rendered yet".into()))?;
        read_texture(&self.gpu, &t.output_tex, t.output.0, t.output.1)
    }

    /// Reads the linear HDR scene target (before post) as RGBA f32 — the
    /// engine's direct output, used by GPU probes.
    pub fn read_hdr(&self) -> Result<(u32, u32, Vec<f32>), GpuError> {
        let t = self.targets.as_ref().ok_or_else(|| GpuError::Validation("nothing rendered yet".into()))?;
        let (w, h) = t.internal;
        let (_, _, bytes) = read_texture(&self.gpu, &t.hdr, w, h)?;
        let out: Vec<f32> = match self.gpu.caps.hdr_format {
            wgpu::TextureFormat::Rgba16Float => bytes.as_chunks::<2>().0.iter().map(|c| half_to_f32(u16::from_le_bytes(*c))).collect(),
            _ => bytes.iter().map(|b| *b as f32 / 255.0).collect(),
        };
        Ok((w, h, out))
    }
}

fn draw_slot(pass: &mut wgpu::RenderPass<'_>, spec: &PassSpec, slot: &SlotBuffers) -> bool {
    let mut next = 0;
    if spec.vertex_stride > 0 {
        let Some((b, _)) = &slot.vertices else { return false };
        pass.set_vertex_buffer(next, b.slice(..));
        next += 1;
    }
    let mut instances = 1u32;
    if spec.instance_stride > 0 {
        let Some((b, n)) = &slot.instances else { return false };
        pass.set_vertex_buffer(next, b.slice(..));
        instances = (*n as u64 * 4).checked_div(spec.instance_stride).unwrap_or(0) as u32;
        if instances == 0 {
            return false;
        }
    }
    if spec.instance_stride > 0 && spec.vertex_stride == 0 {
        pass.draw(0..spec.vertices_per_instance, 0..instances);
        return true;
    }
    match &slot.indices {
        Some((b, n)) if *n > 0 => {
            pass.set_index_buffer(b.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*n, 0, 0..instances);
            true
        }
        _ => {
            let Some((_, nv)) = &slot.vertices else { return false };
            let count = (*nv as u64 * 4 / spec.vertex_stride.max(1)) as u32;
            pass.draw(0..count, 0..instances);
            count > 0
        }
    }
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<(wgpu::Buffer, u32)>,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
    count: u32,
) {
    if bytes.is_empty() {
        *slot = None;
        return;
    }
    let size = (bytes.len() as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
    let reuse = matches!(slot, Some((b, _)) if b.size() >= size);
    if !reuse {
        *slot = Some((
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("engine data"),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            0,
        ));
    }
    if let Some((b, n)) = slot {
        let mut padded;
        let data = if bytes.len() as u64 == size {
            bytes
        } else {
            padded = bytes.to_vec();
            padded.resize(size as usize, 0);
            &padded[..]
        };
        queue.write_buffer(b, 0, data);
        *n = count;
    }
}

fn block_on_scope(scope: wgpu::ErrorScopeGuard) -> Option<String> {
    crate::gpu::block_on(scope.pop()).map(|e| e.to_string())
}

fn half_to_f32(h: u16) -> f32 {
    let s = ((h >> 15) & 1) as u32;
    let e = ((h >> 10) & 0x1f) as u32;
    let m = (h & 0x3ff) as u32;
    let bits = if e == 0 {
        if m == 0 {
            s << 31
        } else {
            // Subnormal: normalize.
            let mut e = 127 - 15 + 1;
            let mut m = m;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            (s << 31) | (e << 23) | ((m & 0x3ff) << 13)
        }
    } else if e == 0x1f {
        (s << 31) | (0xff << 23) | (m << 13)
    } else {
        (s << 31) | ((e + 127 - 15) << 23) | (m << 13)
    };
    f32::from_bits(bits)
}

/// Copies a 2D texture to the CPU (rows tightly packed, top row first).
pub fn read_texture(gpu: &GpuContext, texture: &wgpu::Texture, width: u32, height: u32) -> Result<(u32, u32, Vec<u8>), GpuError> {
    let bpp = texture.format().block_copy_size(None).unwrap_or(4);
    let row = width * bpp;
    let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: padded as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(height) },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([enc.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| GpuError::Validation(e.to_string()))?;
    let mapped = rx.recv().map_err(|e| GpuError::Validation(e.to_string()))?;
    if let Err(e) = mapped {
        // A failed map is usually the symptom: report the device's own error
        // (a lost device and its reason) when it recorded one.
        gpu.check()?;
        return Err(GpuError::Validation(format!("mapping the readback buffer failed: {e}")));
    }
    let view = buffer.slice(..).get_mapped_range().map_err(|e| GpuError::Validation(e.to_string()))?;
    let bytes: &[u8] = &view;
    let mut out = Vec::with_capacity((row * height) as usize);
    for y in 0..height as usize {
        out.extend_from_slice(&bytes[y * padded as usize..y * padded as usize + row as usize]);
    }
    drop(view);
    buffer.unmap();
    gpu.check()?;
    Ok((width, height, out))
}
