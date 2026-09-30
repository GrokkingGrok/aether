// SPDX-License-Identifier: GPL-2.0-or-later
#![forbid(unsafe_code)]

//! Quantum string simulation.
//!
//! The crate owns the filament: its pose, the break, bridges, shockwaves,
//! the traveling pulse, and the particles. It does not import a graphics
//! library. The renderer builds the ribbon, the bloom, and the draw calls
//! from a [`Snapshot`].
//!
//! Low bands move the long bends and the shockwaves. High bands move the
//! ripple, the fast rings, and the sparks. Mids twist the curve and set how
//! readily nearby stretches connect. Silence falls back through the same
//! release into the slow drift.

mod bridges;
mod color;
mod pose;
mod sim;
mod vec3;

pub use bridges::{Bridge, MIN_SEPARATION, bridge_forms, bridges, reach_for};
pub use color::strand_color;
pub use pose::{SAMPLES, Sample, camera_eye, centerline};
pub use sim::{Look, Particle, Snapshot, StringSim, Wave};
pub use vec3::Vec3;
