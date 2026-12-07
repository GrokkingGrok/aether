// SPDX-License-Identifier: GPL-2.0-or-later

//! Fullscreen passes, shared WGSL snippets, and shader hot reload.
//!
//! Effect shaders pull shared code in with a line of the form
//! `#include <name>`. The snippets are `fullscreen` (the vertex shader and
//! its output struct), `noise` (hashes, value noise, and interleaved gradient
//! noise), and `color` (`OKLab` to linear light).
//!
//! With `AETHER_HOT_SHADERS=1` in the environment, a pass rereads its shader
//! file from the source tree when it changes. A shader that fails to compile
//! prints its error and the previous pipeline keeps drawing.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

const SNIPPETS: &[(&str, &str)] = &[
    ("fullscreen", include_str!("shaders/fullscreen.wgsl")),
    ("noise", include_str!("shaders/noise.wgsl")),
    ("color", include_str!("shaders/color.wgsl")),
];

/// How often a hot-reloading pass checks its file.
const WATCH_EVERY: Duration = Duration::from_millis(400);

/// A shader built into the binary, plus where its source lives for hot reload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderSource {
    /// Name used in labels and error messages.
    pub label: &'static str,
    /// The WGSL compiled into the binary.
    pub embedded: &'static str,
    /// Absolute path of the source file in the tree, for hot reload.
    pub path: &'static str,
}

/// A [`ShaderSource`] for `src/shaders/<name>.wgsl` of the calling crate.
///
/// Call it from a file directly inside `src/`.
#[macro_export]
macro_rules! shader {
    ($name:literal) => {
        $crate::pass::ShaderSource {
            label: $name,
            embedded: include_str!(concat!("shaders/", $name, ".wgsl")),
            path: concat!(env!("CARGO_MANIFEST_DIR"), "/src/shaders/", $name, ".wgsl"),
        }
    };
}

/// Replaces each `#include <name>` line with that shared snippet.
///
/// # Errors
/// A line names a snippet that does not exist.
pub fn compose(source: &str) -> Result<String, String> {
    let mut out = String::with_capacity(source.len() + 4096);
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(name) =
            trimmed.strip_prefix("#include <").and_then(|rest| rest.strip_suffix('>'))
        {
            let snippet = SNIPPETS
                .iter()
                .find(|(known, _)| *known == name)
                .map(|(_, text)| *text)
                .ok_or_else(|| format!("unknown snippet <{name}>"))?;
            out.push_str(snippet);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    Ok(out)
}

/// Parses and validates composed WGSL without a GPU.
///
/// # Errors
/// The shader does not parse or does not validate. The message points at the
/// offending line.
pub fn validate(label: &str, source: &str) -> Result<(), String> {
    use wgpu::naga;
    let composed = compose(source)?;
    let module = naga::front::wgsl::parse_str(&composed)
        .map_err(|error| error.emit_to_string_with_path(&composed, label))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|error| error.emit_to_string_with_path(&composed, label))?;
    Ok(())
}

/// The bindings a fullscreen pass takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassLayout {
    /// Size of the uniform block at binding 0, in bytes. A multiple of 16.
    pub uniform_bytes: u64,
    /// How many filterable 2D textures follow. Texture `i` is at binding
    /// `1 + 2i` and its sampler at `2 + 2i`.
    pub textures: u32,
}

/// One fullscreen triangle with a uniform block and some textures.
///
/// The shader provides `vs_main` (usually through `#include <fullscreen>`)
/// and `fs_main`.
#[derive(Debug)]
pub struct FullscreenPass {
    source: ShaderSource,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    bind_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    watch: Option<Watch>,
}

#[derive(Debug)]
struct Watch {
    modified: Option<SystemTime>,
    checked: Instant,
}

impl FullscreenPass {
    /// Builds the pass for `format`.
    ///
    /// # Panics
    /// The embedded shader does not compile. The contract tests catch this
    /// before a build ships.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        source: ShaderSource,
        layout: PassLayout,
        format: wgpu::TextureFormat,
        blend: Option<wgpu::BlendState>,
    ) -> Self {
        if let Err(error) = validate(source.label, source.embedded) {
            panic!("shader {} does not compile:\n{error}", source.label);
        }
        let bind_layout = bind_group_layout(device, source.label, layout);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(source.label),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let composed = compose(source.embedded).unwrap_or_default();
        let pipeline =
            build_pipeline(device, source.label, &composed, &pipeline_layout, format, blend);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(source.label),
            size: layout.uniform_bytes.max(16),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let watch = hot_reload_enabled()
            .then(|| Watch { modified: modified(source.path), checked: Instant::now() });
        Self { source, format, blend, bind_layout, pipeline_layout, pipeline, uniform, watch }
    }

    /// Rebuilds the pipeline if hot reload is on and the shader file changed.
    pub fn refresh(&mut self, device: &wgpu::Device) {
        let Some(watch) = self.watch.as_mut() else {
            return;
        };
        if watch.checked.elapsed() < WATCH_EVERY {
            return;
        }
        watch.checked = Instant::now();
        let now = modified(self.source.path);
        if now == watch.modified {
            return;
        }
        watch.modified = now;
        let Ok(text) = std::fs::read_to_string(self.source.path) else {
            return;
        };
        if let Err(error) = validate(self.source.label, &text) {
            eprintln!("aether: shader {} kept the last good version:\n{error}", self.source.label);
            return;
        }
        let composed = compose(&text).unwrap_or_default();
        self.pipeline = build_pipeline(
            device,
            self.source.label,
            &composed,
            &self.pipeline_layout,
            self.format,
            self.blend,
        );
        eprintln!("aether: reloaded shader {}", self.source.label);
    }

    /// Builds a bind group for `textures` using this pass's own uniform buffer.
    #[must_use]
    pub fn bind_group(
        &self,
        device: &wgpu::Device,
        textures: &[(&wgpu::TextureView, &wgpu::Sampler)],
    ) -> wgpu::BindGroup {
        self.bind_group_with_uniform(device, &self.uniform, textures)
    }

    /// Builds a bind group for `textures` using an external uniform buffer.
    #[must_use]
    pub fn bind_group_with_uniform(
        &self,
        device: &wgpu::Device,
        uniform: &wgpu::Buffer,
        textures: &[(&wgpu::TextureView, &wgpu::Sampler)],
    ) -> wgpu::BindGroup {
        let mut entries = Vec::with_capacity(1 + textures.len() * 2);
        entries.push(wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() });
        for (index, (view, sampler)) in (0_u32..).zip(textures) {
            entries.push(wgpu::BindGroupEntry {
                binding: 1 + 2 * index,
                resource: wgpu::BindingResource::TextureView(view),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + 2 * index,
                resource: wgpu::BindingResource::Sampler(sampler),
            });
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(self.source.label),
            layout: &self.bind_layout,
            entries: &entries,
        })
    }

    /// Draws `vertices` into `target` using a prebuilt bind group without writing uniforms.
    pub fn draw_vertices_with_bind(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clear: Option<wgpu::Color>,
        bind: &wgpu::BindGroup,
        vertices: std::ops::Range<u32>,
    ) {
        let load = clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(self.source.label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(vertices, 0..1);
    }

    /// Draws into `target` using a prebuilt bind group without writing uniforms.
    pub fn draw_with_bind(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clear: Option<wgpu::Color>,
        bind: &wgpu::BindGroup,
    ) {
        self.draw_vertices_with_bind(encoder, target, clear, bind, 0..3);
    }

    /// Updates this pass's uniform buffer and draws `vertices` with a prebuilt bind group.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_vertices_bound(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clear: Option<wgpu::Color>,
        uniform: &[u8],
        bind: &wgpu::BindGroup,
        vertices: std::ops::Range<u32>,
    ) {
        queue.write_buffer(&self.uniform, 0, uniform);
        self.draw_vertices_with_bind(encoder, target, clear, bind, vertices);
    }

    /// Updates this pass's uniform buffer and draws with a prebuilt bind group.
    pub fn draw_bound(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clear: Option<wgpu::Color>,
        uniform: &[u8],
        bind: &wgpu::BindGroup,
    ) {
        self.draw_vertices_bound(queue, encoder, target, clear, uniform, bind, 0..3);
    }

    /// Draws into `target`. `clear` clears first; `None` draws over what is there.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clear: Option<wgpu::Color>,
        uniform: &[u8],
        textures: &[(&wgpu::TextureView, &wgpu::Sampler)],
    ) {
        let bind = self.bind_group(device, textures);
        self.draw_bound(queue, encoder, target, clear, uniform, &bind);
    }
}

/// A linear, clamped sampler, the usual one for screen-sized textures.
#[must_use]
pub fn linear_sampler(device: &wgpu::Device, label: &str) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

fn bind_group_layout(
    device: &wgpu::Device,
    label: &str,
    layout: PassLayout,
) -> wgpu::BindGroupLayout {
    let stages = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: stages,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }];
    for index in 0..layout.textures {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 1 + 2 * index,
            visibility: stages,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 2 + 2 * index,
            visibility: stages,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
    }
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

fn build_pipeline(
    device: &wgpu::Device,
    label: &str,
    composed: &str,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(composed.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn hot_reload_enabled() -> bool {
    std::env::var_os("AETHER_HOT_SHADERS").is_some_and(|value| value == "1")
}

fn modified(path: &str) -> Option<SystemTime> {
    std::fs::metadata(Path::new(path)).and_then(|meta| meta.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::{compose, validate};

    #[test]
    fn includes_expand_and_unknown_ones_fail() {
        let composed = compose("#include <noise>\nfn main_() {}").unwrap_or_default();
        assert!(composed.contains("fn hash21"));
        assert!(compose("#include <nope>").is_err());
    }

    #[test]
    fn the_shared_snippets_validate_together() {
        let source = "#include <fullscreen>\n#include <noise>\n#include <color>\n\
            @fragment fn fs_main(input: FullscreenOut) -> @location(0) vec4<f32> {\n\
            let n = value_noise(input.uv * 4.0) + ign(input.position.xy, 0.0);\n\
            return vec4<f32>(oklab_to_linear(vec3<f32>(0.7, 0.1, n * 0.01)), 1.0);\n}\n";
        if let Err(error) = validate("snippets", source) {
            panic!("{error}");
        }
    }

    #[test]
    fn a_broken_shader_reports_its_line() {
        let error = validate("broken", "fn x() -> f32 { return y; }").err().unwrap_or_default();
        assert!(error.contains("broken"), "{error}");
    }
}
