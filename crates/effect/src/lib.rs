// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! The contract every Aether effect implements, and their shared toolkit.
//!
//! The engine owns audio, bands, drives, the Feel sliders, bloom, tonemapping,
//! the panel, displays, and settings. An effect only receives [`Update`] values
//! and draws into the HDR target it is handed in [`EffectFrame`]. Adding an
//! effect is a crate that implements [`Effect`] plus one line in the registry.
//!
//! The toolkit holds what effects would otherwise copy: `OKLab` color and the
//! shared palettes ([`color`]), smooth motion ([`motion`]), fullscreen passes
//! with shared WGSL snippets and hot reload ([`pass`]), and [`contract`], the
//! checks every registered effect must pass.

pub mod color;
pub mod contract;
mod controls;
pub mod motion;
pub mod pass;
mod test_pattern;

pub use aether_bands::{BAND_COUNT, LABELS as BAND_LABELS};
pub use aether_drive::{Band, Drives, Feel};
pub use controls::{Control, ControlKind, Look};
pub use glam;
pub use test_pattern::TestPattern;
pub use wgpu;

/// Format of the HDR target every effect draws into.
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// What the engine and the panel need to know about an effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectInfo {
    /// Stable id used in `settings.toml`, such as `kaleido`.
    pub id: &'static str,
    /// Name in the Effect menu.
    pub name: &'static str,
    /// Accent color for the panel's sliders, as sRGB bytes.
    pub accent: [u8; 3],
    /// What each band does in this effect, shown when hovering its pill.
    pub band_roles: [&'static str; BAND_COUNT],
    /// The effect's own Look controls, drawn by the panel in this order.
    pub controls: &'static [Control],
}

/// The device an effect builds its resources on.
#[derive(Debug, Clone, Copy)]
pub struct Gpu<'a> {
    /// The device.
    pub device: &'a wgpu::Device,
    /// Its queue.
    pub queue: &'a wgpu::Queue,
}

/// Inputs for one step of an effect.
#[derive(Debug, Clone, Copy)]
pub struct Update<'a> {
    /// The music, already weighted by the band sliders and Punch, and smoothed.
    pub drives: &'a Drives,
    /// The Feel sliders. Effects read `speed`; the engine applies the rest.
    pub feel: &'a Feel,
    /// This effect's Look control values.
    pub look: &'a Look,
    /// Seconds since the previous step, at most a quarter second.
    pub dt: f32,
    /// Width over height of the output.
    pub aspect: f32,
}

/// One frame to draw.
pub struct EffectFrame<'a> {
    /// The device.
    pub device: &'a wgpu::Device,
    /// Its queue, for uniform uploads.
    pub queue: &'a wgpu::Queue,
    /// Encoder the effect records its passes into.
    pub encoder: &'a mut wgpu::CommandEncoder,
    /// The [`HDR_FORMAT`] target. The effect must cover every pixel, usually by
    /// clearing it first. Values above 1 bloom.
    pub target: &'a wgpu::TextureView,
    /// Target width in pixels.
    pub width: u32,
    /// Target height in pixels.
    pub height: u32,
}

/// A picture Aether can show.
///
/// The engine calls [`Self::prepare`] once, then [`Self::update`] and
/// [`Self::render`] every frame. Effects must be deterministic: the same
/// sequence of updates gives the same pictures. The contract checks rely on it.
pub trait Effect {
    /// Static description: id, name, band roles, and Look controls.
    fn info(&self) -> &'static EffectInfo;

    /// Builds GPU resources. Called once, before the first render.
    fn prepare(&mut self, gpu: &Gpu<'_>);

    /// Advances the effect's own state. No GPU work happens here.
    fn update(&mut self, update: &Update<'_>);

    /// Records the passes that draw the current state into the target.
    fn render(&mut self, frame: &mut EffectFrame<'_>);
}
