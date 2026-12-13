//! CO-04 (GPU): the production prelude's palette path on a real adapter —
//! the same uniform block, the same table binding and the same WGSL every
//! engine uses — against its CPU reference: classic palettes keep their
//! release colours, transfer maps are sampled exactly, reverse and phase
//! move the coordinate, cyclic maps wrap without a seam and saturation 0
//! is grey. Needs a GPU adapter.

#[path = "../../../test-support/probes.rs"]
mod probes;

use sg_geometry::palette::{color_matrix, lut, PALETTES};
use sg_geometry::uniforms::FrameUniforms;
use sg_render::renderer::LUT_BYTES;
use wgpu::util::DeviceExt;

const W: u32 = 256;

/// Renders `palette(x)` for x across 256 pixels with the given uniforms.
fn render_palette(g: &sg_render::GpuContext, u: &FrameUniforms, table: &[[f32; 4]; 256]) -> Vec<[f32; 3]> {
    let src = format!(
        "{}\n@fragment\nfn fs_main(in: VsFull) -> FsOut {{\n    var o: FsOut;\n    let x = (in.pos.x - 0.5) / 255.0;\n    o.color = vec4(palette(x * F.extra[0].x + F.extra[0].y), 1.0);\n    return o;\n}}\n",
        sg_geometry::PRELUDE
    );
    let d = &g.device;
    let module =
        d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("palette probe"), source: wgpu::ShaderSource::Wgsl(src.into()) });
    let entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    };
    let bgl = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[entry(0), entry(1)] });
    let ubuf = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::bytes_of(u),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let lbuf = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(table),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    assert_eq!(std::mem::size_of_val(table) as u64, LUT_BYTES);
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: lbuf.as_entire_binding() },
        ],
    });
    let layout =
        d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
    let fmt = wgpu::TextureFormat::Rgba16Float;
    let pipe = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState { format: fmt, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let tex = d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: W, height: 1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    let mut enc = d.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipe);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    g.queue.submit([enc.finish()]);
    let (_, _, bytes) = sg_render::renderer::read_texture(g, &tex, W, 1).unwrap();
    bytes
        .chunks(8)
        .map(|p| {
            let h = |i: usize| half(u16::from_le_bytes([p[2 * i], p[2 * i + 1]]));
            [h(0), h(1), h(2)]
        })
        .collect()
}

fn half(h: u16) -> f32 {
    let s = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32;
    if e == 0 {
        s * m * 2f32.powi(-24)
    } else {
        s * (1.0 + m / 1024.0) * 2f32.powi(e - 15)
    }
}

/// CPU reference of the prelude's `palette`.
fn reference(u: &FrameUniforms, table: &[[f32; 4]; 256], t_in: f32) -> [f32; 3] {
    let mut t = t_in.clamp(0.0, 1.0);
    if u.color0[3] < 0.0 {
        t = 1.0 - t;
    }
    t = 0.5 + (t - 0.5) * u.color1[1] + u.color1[0];
    let cyc = u.color0[1] > 0.5;
    let m = t - 2.0 * (t * 0.5).floor();
    let t = if cyc { t - t.floor() } else { 1.0 - (1.0 - m).abs() };
    let x = t * if cyc { 256.0 } else { 255.0 };
    let i0 = (x as i32).min(255) as usize;
    let i1 = if cyc { (i0 + 1) & 255 } else { (i0 + 1).min(255) };
    let f = (x - i0 as f32).clamp(0.0, 1.0);
    let c: [f32; 3] = std::array::from_fn(|k| table[i0][k] * (1.0 - f) + table[i1][k] * f);
    let mm = u.color_mat;
    std::array::from_fn(|r| (mm[0][r] * c[0] + mm[1][r] * c[1] + mm[2][r] * c[2]).max(0.0))
}

fn uniforms(palette: u32, hue: f64, sat: f64, reverse: bool, phase: f32, spread: f32, scale_offset: (f32, f32)) -> FrameUniforms {
    FrameUniforms {
        resolution: [W as f32, 1.0, 1.0 / W as f32, 1.0],
        color0: [
            (palette >= 8) as u8 as f32,
            sg_geometry::palette::is_cyclic(palette) as u8 as f32,
            sat as f32,
            if reverse { -1.0 } else { 1.0 },
        ],
        color1: [phase, spread, 0.0, 0.0],
        color_mat: color_matrix(hue, 0.5, sat),
        extra: {
            let mut e = [[0.0; 4]; 16];
            e[0] = [scale_offset.0, scale_offset.1, 0.0, 0.0];
            e
        },
        ..Default::default()
    }
}

#[test]
fn the_shader_palette_matches_its_cpu_reference_and_the_release_colours() {
    let Some(g) = probes::gpu() else { return };
    let cases = [
        // (palette, hue, saturation, reverse, phase, spread, x scale/offset)
        (0u32, 0.0, 1.0, false, 0.0f32, 1.0f32, (1.0f32, 0.0f32)),
        (5, 1.1, 1.0, false, 0.0, 1.0, (1.0, 0.0)),
        (8, 0.0, 1.0, false, 0.0, 1.0, (1.0, 0.0)),
        (8, 0.0, 1.0, true, 0.0, 1.0, (1.0, 0.0)),
        (9, 0.0, 1.0, false, 0.3, 1.0, (1.0, 0.0)),
        (12, 0.0, 1.0, false, 0.37, 1.0, (1.0, 0.0)),
        (14, 0.0, 1.0, false, 0.0, 1.7, (1.0, 0.0)),
        (10, 0.0, 0.0, false, 0.0, 1.0, (1.0, 0.0)),
        (3, 0.0, 1.0, false, 0.6, 1.0, (1.0, 0.0)),
    ];
    for (pal, hue, sat, rev, phase, spread, so) in cases {
        let (table, _) = lut(pal).unwrap();
        let u = uniforms(pal, hue, sat, rev, phase, spread, so);
        let gpu = render_palette(&g, &u, &table);
        let mut worst = 0.0f32;
        for (i, px) in gpu.iter().enumerate() {
            let x = i as f32 / 255.0 * so.0 + so.1;
            let want = reference(&u, &table, x);
            for k in 0..3 {
                // Rgba16Float stores ~3 significant digits.
                let err = (px[k] - want[k]).abs() / want[k].abs().max(0.05);
                worst = worst.max(err);
            }
        }
        println!("palette {pal} hue {hue} sat {sat} rev {rev} phase {phase} spread {spread}: worst relative error {worst:.4}");
        assert!(worst < 0.01, "palette {pal}: GPU and CPU differ by {worst}");
        if sat == 0.0 {
            assert!(gpu.iter().all(|p| (p[0] - p[1]).abs() < 2e-3 && (p[1] - p[2]).abs() < 2e-3), "saturation 0 is grey");
        }
    }
    // A classic palette with neutral controls is the release colour: the
    // stops at 0, 1/3, 2/3, 1 (pixels 0, 85, 170, 255).
    let (table, _) = lut(6).unwrap();
    let gpu = render_palette(&g, &uniforms(6, 0.0, 1.0, false, 0.0, 1.0, (1.0, 0.0)), &table);
    for (k, px) in [(0usize, 0usize), (1, 85), (2, 170), (3, 255)] {
        let s = PALETTES[6][k];
        for c in 0..3 {
            assert!((gpu[px][c] - s[c]).abs() <= 0.002 + 0.002 * s[c], "Solar stop {k}: {:?} vs {s:?}", gpu[px]);
        }
    }
    // Cyclic wrap: Iridescence moved by a phase that puts the seam inside
    // the strip shows no jump larger than its ordinary step.
    let (table, _) = lut(12).unwrap();
    let gpu = render_palette(&g, &uniforms(12, 0.0, 1.0, false, 0.5, 1.0, (1.0, 0.0)), &table);
    let step = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
    let worst = gpu.windows(2).map(|w| step(w[0], w[1])).fold(0.0, f32::max);
    assert!(worst < 0.03, "a jump of {worst} across the cyclic seam");
}
